//! Le moteur audio : le son de la séquence pendant la lecture, et l'horloge
//! qui fait foi pour l'image.
//!
//! Trois fils :
//! - le **mixage** (`kino-mixage`) calcule le son avec `mix_sequence` (le même
//!   que l'export) par blocs, et remplit un tampon circulaire de 200 ms ;
//! - le **rappel audio** du système vide ce tampon vers la carte son. Il
//!   n'attend jamais et n'alloue jamais : verrou essayé (`try_lock`), et
//!   du silence quand le tampon est vide (compté) ;
//! - la **sortie** (`kino-audio-sortie`) garde le flux `cpal`, qui ne peut pas
//!   changer de fil.
//!
//! L'horloge compte les échantillons réellement joués, moins la latence de
//! la carte : l'image montrée est celle de l'instant entendu. Si le mixage
//! prend du retard, l'horloge s'arrête avec le son au lieu de filer sans lui.
//!
//! Sans sortie (`without_output`), le moteur tourne pareil et les tests
//! appellent eux-mêmes [`Shared::render`], comme le ferait la carte son.

use crate::playback::{Clock, Transport};
use crate::viewer::Job;
use kino_core::{Id, Project, Time, TICKS_PER_SECOND};
use kino_render::{mix_sequence, sample_at, MediaSounds, MIX_CHANNELS};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Instants mixés à la fois.
const BLOCK: usize = 1024;
/// Réserve du tampon circulaire.
const BUFFER_MS: usize = 200;

/// Ce que partagent le fil de mixage, le rappel audio et l'interface.
pub struct Shared {
    rate: u32,
    consumer: Mutex<Option<Consumer<f32>>>,
    playing: AtomicBool,
    /// Instants joués depuis le début de la lecture en cours.
    played: AtomicU64,
    underruns: AtomicU64,
    /// Crêtes depuis la dernière lecture des niveaux (bits d'un f32 positif).
    peaks: [AtomicU32; 2],
    /// Délai entre le rappel et la sortie réelle du son, en nanosecondes.
    latency_ns: AtomicU64,
}

impl Shared {
    fn new(rate: u32) -> Shared {
        Shared {
            rate,
            consumer: Mutex::new(None),
            playing: AtomicBool::new(false),
            played: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            peaks: [AtomicU32::new(0), AtomicU32::new(0)],
            latency_ns: AtomicU64::new(0),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Instants prêts dans le tampon (tests).
    pub fn buffered(&self) -> usize {
        match self.consumer.try_lock() {
            Ok(guard) => guard.as_ref().map_or(0, |c| c.slots() / MIX_CHANNELS),
            Err(_) => 0,
        }
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    /// Remplit `out` (entrelacé, `channels` canaux) : c'est le rappel audio.
    /// N'attend jamais, n'alloue jamais.
    pub fn render<T: cpal::Sample + cpal::FromSample<f32>>(&self, out: &mut [T], channels: usize) {
        let silence = T::EQUILIBRIUM;
        let mut guard = if self.playing.load(Ordering::Acquire) { self.consumer.try_lock().ok() } else { None };
        let Some(consumer) = guard.as_mut().and_then(|g| g.as_mut()) else {
            out.fill(silence);
            return;
        };
        let channels = channels.max(1);
        let (mut peak, mut played, mut short) = ([0f32; 2], 0u64, false);
        for frame in out.chunks_mut(channels) {
            if consumer.slots() < MIX_CHANNELS {
                frame.fill(silence);
                short = true;
                continue;
            }
            let l = consumer.pop().unwrap_or(0.0);
            let r = consumer.pop().unwrap_or(0.0);
            peak = [peak[0].max(l.abs()), peak[1].max(r.abs())];
            let (l, r) = (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0));
            if channels == 1 {
                frame[0] = T::from_sample((l + r) * 0.5);
            } else {
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(r);
                frame[2..].fill(silence);
            }
            played += 1;
        }
        drop(guard);
        self.played.fetch_add(played, Ordering::AcqRel);
        if short {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }
        for (slot, value) in self.peaks.iter().zip(peak) {
            // Pour des flottants positifs, l'ordre des bits est celui des valeurs.
            slot.fetch_max(value.to_bits(), Ordering::Relaxed);
        }
    }

    /// Arrête le son tout de suite (depuis l'interface).
    fn halt(&self) {
        self.playing.store(false, Ordering::Release);
        if let Ok(mut consumer) = self.consumer.lock() {
            *consumer = None;
        }
        self.played.store(0, Ordering::Release);
    }
}

/// L'instant entendu : départ + échantillons joués (moins la latence) × vitesse.
struct AudioClock {
    shared: Arc<Shared>,
    origin: Time,
    speed: i32,
}

impl Clock for AudioClock {
    fn now(&self) -> Time {
        let rate = self.shared.rate as i128;
        let played = self.shared.played.load(Ordering::Acquire) as i128;
        let latency = self.shared.latency_ns.load(Ordering::Relaxed) as i128 * rate / 1_000_000_000;
        let heard = (played - latency).max(0);
        Time(self.origin.0 + (heard * self.speed as i128 * TICKS_PER_SECOND as i128 / rate) as i64)
    }
}

enum Command {
    Play { project: Arc<Project>, sequence_id: Id, from: Time, speed: i32 },
    Stop,
}

/// Le son en cours de mixage.
struct Mixing {
    project: Arc<Project>,
    sequence_id: Id,
    /// Prochain échantillon (sur la timeline) : à l'envers, la fin (exclue) du prochain bloc.
    position: i64,
    speed: i32,
    producer: Producer<f32>,
    warned: bool,
}

impl Mixing {
    /// Remplit le tampon tant qu'il y a la place d'un bloc.
    fn fill(&mut self, sounds: &mut MediaSounds, rate: u32) {
        while self.producer.slots() >= BLOCK * MIX_CHANNELS {
            for sample in self.block(sounds, rate) {
                let _ = self.producer.push(sample);
            }
        }
    }

    /// Un bloc de `BLOCK` instants, à la vitesse et dans le sens voulus :
    /// `k` fois plus de son mixé, un instant sur `k` gardé.
    fn block(&mut self, sounds: &mut MediaSounds, rate: u32) -> Vec<f32> {
        let k = self.speed.unsigned_abs().max(1) as usize;
        let span = BLOCK * k;
        let first = if self.speed < 0 { self.position - span as i64 } else { self.position };
        self.position = if self.speed < 0 { first } else { first + span as i64 };
        let mixed = match mix_sequence(&self.project, self.sequence_id, first, span, rate, sounds) {
            Ok(mixed) => {
                if !mixed.warnings.is_empty() && !self.warned {
                    tracing::warn!("son de la lecture : {}", mixed.warnings.join(" ; "));
                    self.warned = true;
                }
                mixed.samples
            }
            Err(e) => {
                if !self.warned {
                    tracing::warn!("son de la lecture impossible : {e}");
                    self.warned = true;
                }
                vec![0.0; span * MIX_CHANNELS]
            }
        };
        let mut out = Vec::with_capacity(BLOCK * MIX_CHANNELS);
        for i in 0..BLOCK {
            let j = if self.speed < 0 { span - 1 - i * k } else { i * k };
            out.extend_from_slice(&mixed[j * MIX_CHANNELS..(j + 1) * MIX_CHANNELS]);
        }
        out
    }
}

fn mixer(shared: Arc<Shared>, commands: Receiver<Command>) {
    let mut sounds = MediaSounds::new(256 << 20);
    let mut current: Option<Mixing> = None;
    loop {
        let command = if current.is_some() {
            match commands.recv_timeout(Duration::from_millis(5)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match commands.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        };
        match command {
            Some(Command::Stop) => current = None,
            Some(Command::Play { project, sequence_id, from, speed }) => {
                let capacity = shared.rate as usize * BUFFER_MS / 1000 * MIX_CHANNELS;
                let (producer, consumer) = RingBuffer::new(capacity);
                let position = sample_at(from, shared.rate);
                let mut mixing = Mixing { project, sequence_id, position, speed, producer, warned: false };
                // Plein avant de jouer : pas de silence au départ.
                mixing.fill(&mut sounds, shared.rate);
                if let Ok(mut slot) = shared.consumer.lock() {
                    *slot = Some(consumer);
                }
                shared.played.store(0, Ordering::Release);
                shared.playing.store(true, Ordering::Release);
                current = Some(mixing);
            }
            None => {}
        }
        if let Some(mixing) = &mut current {
            mixing.fill(&mut sounds, shared.rate);
        }
    }
}

/// Le moteur : à garder tant que l'application tourne.
pub struct AudioEngine {
    shared: Arc<Shared>,
    commands: Option<Sender<Command>>,
    mixer: Option<JoinHandle<()>>,
    /// Fil qui garde le flux de la carte son, et de quoi l'arrêter.
    output: Option<(Sender<()>, JoinHandle<()>)>,
    device: String,
}

impl AudioEngine {
    /// Un moteur sans carte son : le son se lit par `shared().render` (tests).
    pub fn without_output(rate: u32) -> AudioEngine {
        AudioEngine::with_shared(Arc::new(Shared::new(rate)), None, "aucune".into())
    }

    fn with_shared(shared: Arc<Shared>, output: Option<(Sender<()>, JoinHandle<()>)>, device: String) -> AudioEngine {
        let (tx, rx) = mpsc::channel();
        let mixer = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("kino-mixage".into())
                .spawn(move || mixer(shared, rx))
                .expect("impossible de lancer le fil de mixage")
        };
        AudioEngine { shared, commands: Some(tx), mixer: Some(mixer), output, device }
    }

    /// Ouvre la sortie son par défaut du système.
    pub fn open() -> Result<AudioEngine, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(Arc<Shared>, String), String>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("kino-audio-sortie".into())
            .spawn(move || {
                let stream = match open_stream() {
                    Ok((stream, shared, name)) => {
                        let _ = ready_tx.send(Ok((shared, name)));
                        stream
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                // Le flux vit tant que le moteur n'a pas demandé l'arrêt.
                let _ = stop_rx.recv();
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok((shared, name))) => Ok(AudioEngine::with_shared(shared, Some((stop_tx, thread)), name)),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err("la sortie son ne répond pas".into()),
        }
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Nom du périphérique de sortie.
    pub fn device(&self) -> &str {
        &self.device
    }

    fn send(&self, command: Command) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(command);
        }
    }
}

impl Transport for AudioEngine {
    fn play(&self, job: &Job, speed: i32) -> Arc<dyn Clock> {
        // L'ancien son s'arrête ici, tout de suite : l'horloge rendue repart de zéro.
        self.shared.halt();
        let speed = if speed == 0 { 1 } else { speed };
        self.send(Command::Play {
            project: Arc::clone(&job.project),
            sequence_id: job.sequence_id,
            from: job.at,
            speed,
        });
        Arc::new(AudioClock { shared: Arc::clone(&self.shared), origin: job.at, speed })
    }

    fn stop(&self) {
        self.shared.halt();
        self.send(Command::Stop);
    }

    fn levels(&self) -> Option<[f32; 2]> {
        let peak = |i: usize| f32::from_bits(self.shared.peaks[i].swap(0, Ordering::Relaxed));
        Some([peak(0), peak(1)])
    }

    fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.halt();
        self.commands = None;
        if let Some(mixer) = self.mixer.take() {
            let _ = mixer.join();
        }
        if let Some((stop, thread)) = self.output.take() {
            let _ = stop.send(());
            let _ = thread.join();
        }
    }
}

/// Le flux de la sortie par défaut, au format qu'elle préfère.
fn open_stream() -> Result<(cpal::Stream, Arc<Shared>, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("aucune sortie son")?;
    let name = device.description().map(|d| d.to_string()).unwrap_or_else(|_| "sortie par défaut".into());
    let supported = device.default_output_config().map_err(|e| format!("sortie son {name} : {e}"))?;
    let config = supported.config();
    let channels = config.channels as usize;
    let shared = Arc::new(Shared::new(config.sample_rate));
    let on_error = |e: cpal::Error| tracing::warn!("sortie son : {e}");
    macro_rules! build {
        ($t:ty) => {{
            let shared = Arc::clone(&shared);
            device.build_output_stream::<$t, _, _>(
                config.clone(),
                move |data: &mut [$t], info: &cpal::OutputCallbackInfo| {
                    let ts = info.timestamp();
                    let latency = ts.playback.duration_since(ts.callback);
                    shared.latency_ns.store(latency.as_nanos() as u64, Ordering::Relaxed);
                    shared.render(data, channels);
                },
                on_error,
                None,
            )
        }};
    }
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => build!(f32),
        cpal::SampleFormat::I16 => build!(i16),
        cpal::SampleFormat::I32 => build!(i32),
        cpal::SampleFormat::U16 => build!(u16),
        other => return Err(format!("format de la sortie son non pris en charge : {other}")),
    }
    .map_err(|e| format!("sortie son {name} : {e}"))?;
    stream.play().map_err(|e| format!("sortie son {name} : {e}"))?;
    tracing::info!("sortie son : {name}, {} Hz, {channels} canaux, {}", config.sample_rate, supported.sample_format());
    Ok((stream, shared, name))
}
