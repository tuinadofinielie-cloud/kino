//! La lecture : un fil compose les images à la suite, quelques-unes
//! d'avance, avec des décodeurs qui restent ouverts (`StreamFrames`) ;
//! l'interface montre à chaque affichage l'image de l'instant donné par
//! l'horloge.
//!
//! Deux façons de rester à l'heure quand le rendu ne suit pas :
//! - le fil saute directement à l'instant de l'horloge s'il est en retard
//!   (images « sautées », jamais rendues) ;
//! - l'interface jette les images arrivées trop tard (« en retard »).
//!
//! L'horloge vient d'un `Transport` : le moteur audio (l'instant entendu fait
//! foi), ou la montre du système quand il n'y a pas de sortie son. La lecture
//! va dans les deux sens et à plusieurs vitesses (J/K/L) : seule l'horloge
//! connaît la vitesse, le fil de rendu ne connaît que le sens.

use crate::viewer::{Job, Shown};
use kino_core::{Fps, Time, TICKS_PER_SECOND};
use kino_render::{DisplayImage, EffectRegistry, Gpu, StreamFrames};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Images rendues d'avance au plus (le fil attend ensuite qu'on les prenne).
pub const AHEAD: usize = 6;

/// L'instant de lecture (sur la timeline).
pub trait Clock: Send + Sync {
    fn now(&self) -> Time;
}

/// La montre du système, partie de `from`, à `speed` fois la vitesse normale
/// (négatif : à l'envers).
pub struct WallClock {
    started: Instant,
    from: Time,
    speed: i32,
}

impl WallClock {
    pub fn new(from: Time, speed: i32) -> WallClock {
        WallClock { started: Instant::now(), from, speed }
    }
}

impl Clock for WallClock {
    fn now(&self) -> Time {
        let elapsed = self.started.elapsed();
        let ticks = elapsed.as_nanos() as i128 * TICKS_PER_SECOND as i128 / 1_000_000_000;
        Time(self.from.0 + (ticks * self.speed as i128) as i64)
    }
}

/// Le pré-roulage : arrêtée à `from` jusqu'à `go`, puis l'horloge donnée.
/// La lecture rend sa première image pendant que le temps est arrêté ; le son
/// et la montre ne partent qu'ensuite, sinon les images du début (le temps de
/// lancer les décodeurs, une demi-seconde) seraient sautées.
pub struct Preroll {
    from: Time,
    inner: std::sync::OnceLock<Arc<dyn Clock>>,
}

impl Preroll {
    pub fn new(from: Time) -> Preroll {
        Preroll { from, inner: std::sync::OnceLock::new() }
    }

    /// Le temps part avec `clock` (une seule fois ; les suivantes sont ignorées).
    pub fn go(&self, clock: Arc<dyn Clock>) {
        let _ = self.inner.set(clock);
    }

    pub fn started(&self) -> bool {
        self.inner.get().is_some()
    }
}

impl Clock for Preroll {
    fn now(&self) -> Time {
        self.inner.get().map_or(self.from, |clock| clock.now())
    }
}

/// Ce qui fait avancer le temps pendant la lecture : lance (et arrête) le son
/// et donne l'horloge.
pub trait Transport: Send + Sync {
    /// Lance la lecture de `job.sequence_id` à partir de `job.at`, à `speed`
    /// fois la vitesse normale (négatif : à l'envers) ; renvoie son horloge.
    fn play(&self, job: &Job, speed: i32) -> Arc<dyn Clock>;
    fn stop(&self) {}
    /// Crêtes (gauche, droite) depuis le dernier appel, si un son sort.
    fn levels(&self) -> Option<[f32; 2]> {
        None
    }
    /// Fois où la sortie son a manqué d'échantillons (silence joué).
    fn underruns(&self) -> u64 {
        0
    }
}

/// Sans son : la montre du système.
pub struct WallTransport;

impl Transport for WallTransport {
    fn play(&self, job: &Job, speed: i32) -> Arc<dyn Clock> {
        Arc::new(WallClock::new(job.at, speed))
    }
}

/// Pour les tests : une horloge réglée à la main, posée au départ de chaque
/// lecture ; garde la dernière vitesse demandée.
#[derive(Default)]
pub struct ManualTransport {
    pub clock: Arc<ManualClock>,
    pub speed: std::sync::atomic::AtomicI32,
    pub stops: AtomicU64,
    /// Lectures lancées (après le pré-roulage).
    pub plays: AtomicU64,
}

impl Transport for ManualTransport {
    fn play(&self, job: &Job, speed: i32) -> Arc<dyn Clock> {
        self.clock.set(job.at);
        self.speed.store(speed, Ordering::Relaxed);
        self.plays.fetch_add(1, Ordering::Relaxed);
        Arc::clone(&self.clock) as Arc<dyn Clock>
    }

    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::Relaxed);
    }
}

/// Une horloge réglée à la main (tests) : `set` la fait avancer.
#[derive(Default)]
pub struct ManualClock(std::sync::atomic::AtomicI64);

impl ManualClock {
    pub fn new(at: Time) -> ManualClock {
        ManualClock(std::sync::atomic::AtomicI64::new(at.0))
    }

    pub fn set(&self, at: Time) {
        self.0.store(at.0, Ordering::Relaxed);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Time {
        Time(self.0.load(Ordering::Relaxed))
    }
}

/// Numéro de l'image affichée à l'instant `t`.
fn frame_index(fps: Fps, t: Time) -> i64 {
    (t.0 as i128 * fps.num as i128).div_euclid(TICKS_PER_SECOND as i128 * fps.den as i128) as i64
}

/// Ce que la lecture a compté.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Images montrées par seconde, sur la dernière seconde.
    pub fps: f64,
    pub shown: u64,
    /// Jamais rendues : le fil a sauté à l'heure.
    pub skipped: u64,
    /// Rendues mais arrivées après leur instant.
    pub late: u64,
}

pub struct Playback {
    job: Job,
    fps: Fps,
    end: Time,
    reverse: bool,
    clock: Arc<dyn Clock>,
    frames: Option<Receiver<Shown>>,
    thread: Option<JoinHandle<()>>,
    skipped: Arc<AtomicU64>,
    /// Arrivée avant son heure : montrée plus tard.
    pending: Option<Shown>,
    shown: u64,
    late: u64,
    recent: VecDeque<Instant>,
    failure: Option<String>,
}

impl Playback {
    /// Lit `job.sequence_id` à partir de `job.at`, à l'heure de `clock`, vers
    /// la fin ou (`reverse`) vers le début.
    /// `copy_pixels` : ramener aussi les pixels en mémoire (comme la visionneuse).
    pub fn start(
        gpu: Arc<Gpu>,
        effects: Arc<EffectRegistry>,
        job: Job,
        clock: Arc<dyn Clock>,
        reverse: bool,
        copy_pixels: bool,
        notify: Box<dyn Fn() + Send>,
    ) -> Playback {
        let sequence = job.project.sequence(job.sequence_id).expect("séquence de la demande");
        let (fps, end) = (sequence.settings.fps, sequence.duration());
        let (tx, rx) = mpsc::sync_channel::<Shown>(AHEAD);
        let skipped: Arc<AtomicU64> = Arc::default();
        let thread = {
            let (job, clock, skipped) = (job.clone(), Arc::clone(&clock), Arc::clone(&skipped));
            std::thread::Builder::new()
                .name("kino-lecture".into())
                .spawn(move || {
                    let mut streams = StreamFrames::new();
                    let mut source = job.frames(&mut streams);
                    let last = frame_index(fps, end - Time(1));
                    let step = if reverse { -1 } else { 1 };
                    let mut n = frame_index(fps, job.at).min(last);
                    while (0..=last).contains(&n) {
                        // En retard sur l'horloge : on saute à l'heure.
                        let now = frame_index(fps, clock.now());
                        let behind = (now - n) * step;
                        if behind > 0 {
                            skipped.fetch_add(behind as u64, Ordering::Relaxed);
                            n = now;
                            if !(0..=last).contains(&n) {
                                break;
                            }
                        }
                        let at = fps.frames_to_time(n);
                        let started = Instant::now();
                        let rendered = kino_render::render_sequence(
                            &gpu,
                            &job.project,
                            &effects,
                            job.sequence_id,
                            at,
                            job.preview.scale(),
                            &mut source,
                        );
                        let shown = rendered.map_err(|e| e.to_string()).and_then(|r| {
                            let image: DisplayImage = r.image.to_display(&gpu);
                            let pixels = if copy_pixels {
                                Some(image.download(&gpu).map_err(|e| e.to_string())?.pixels)
                            } else {
                                None
                            };
                            let job = Job { at, ..job.clone() };
                            Ok(Shown { job, image, pixels, warnings: r.warnings, elapsed: started.elapsed() })
                        });
                        let Ok(shown) = shown.inspect_err(|e| tracing::warn!("lecture : image impossible : {e}"))
                        else {
                            break;
                        };
                        // Attend qu'il y ait de la place ; la lecture arrêtée, on s'en va.
                        if tx.send(shown).is_err() {
                            break;
                        }
                        notify();
                        n += step;
                    }
                })
                .expect("impossible de lancer le fil de lecture")
        };
        Playback {
            job,
            fps,
            end,
            reverse,
            clock,
            frames: Some(rx),
            thread: Some(thread),
            skipped,
            pending: None,
            shown: 0,
            late: 0,
            recent: VecDeque::new(),
            failure: None,
        }
    }

    pub fn job(&self) -> &Job {
        &self.job
    }

    /// L'instant de lecture, jamais hors de la séquence.
    pub fn now(&self) -> Time {
        self.clock.now().clamp(Time::ZERO, self.end)
    }

    /// La lecture est arrivée au bout (au début, à l'envers).
    pub fn finished(&self) -> bool {
        if self.reverse {
            self.clock.now() <= Time::ZERO
        } else {
            self.clock.now() >= self.end
        }
    }

    pub fn reverse(&self) -> bool {
        self.reverse
    }

    /// L'image `at` est-elle due à l'instant `now` (dans le sens de lecture) ?
    fn due(&self, at: Time, now: Time) -> bool {
        let (a, n) = (frame_index(self.fps, at), frame_index(self.fps, now));
        if self.reverse {
            a >= n
        } else {
            a <= n
        }
    }

    /// L'image à montrer maintenant, si une nouvelle est arrivée : la plus
    /// récente dont l'instant est passé. Les plus anciennes sont jetées.
    pub fn take(&mut self) -> Option<Shown> {
        let now = self.clock.now();
        let mut found: Option<Shown> = None;
        loop {
            let next = match self.pending.take() {
                Some(s) => s,
                None => match self.frames.as_ref().map(Receiver::try_recv) {
                    Some(Ok(s)) => s,
                    Some(Err(TryRecvError::Disconnected)) => {
                        if found.is_none() && self.shown == 0 && !self.finished() {
                            self.failure = Some("le fil de lecture s'est arrêté".into());
                        }
                        break;
                    }
                    _ => break,
                },
            };
            if !self.due(next.job.at, now) {
                self.pending = Some(next);
                break;
            }
            if found.replace(next).is_some() {
                self.late += 1;
            }
        }
        if found.is_some() {
            self.shown += 1;
            let at = Instant::now();
            self.recent.push_back(at);
            while self.recent.front().is_some_and(|t| at - *t > Duration::from_secs(1)) {
                self.recent.pop_front();
            }
        }
        found
    }

    pub fn stats(&self) -> Stats {
        // Sur la fenêtre qu'on a (moins d'une seconde au début).
        let fps = match (self.recent.front(), self.recent.back()) {
            (Some(a), Some(b)) if self.recent.len() > 1 => {
                (self.recent.len() - 1) as f64 / (*b - *a).as_secs_f64().max(1e-3)
            }
            _ => 0.0,
        };
        Stats { fps, shown: self.shown, skipped: self.skipped.load(Ordering::Relaxed), late: self.late }
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Instant de l'image suivant `t` (pour savoir quand redessiner).
    pub fn next_frame_after(&self, t: Time) -> Time {
        self.fps.frames_to_time(frame_index(self.fps, t) + 1)
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        // Fermer le canal libère le fil s'il attendait de la place.
        self.pending = None;
        self.frames = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
