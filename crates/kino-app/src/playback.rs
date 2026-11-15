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
//! L'horloge est un trait : pour l'instant la montre du système ; au moteur
//! audio (4.5), c'est l'instant entendu qui fera foi.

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

/// La montre du système, partie de `from`.
pub struct WallClock {
    started: Instant,
    from: Time,
}

impl WallClock {
    pub fn new(from: Time) -> WallClock {
        WallClock { started: Instant::now(), from }
    }
}

impl Clock for WallClock {
    fn now(&self) -> Time {
        let elapsed = self.started.elapsed();
        let ticks = elapsed.as_nanos() * TICKS_PER_SECOND as u128 / 1_000_000_000;
        Time(self.from.0 + ticks as i64)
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

/// Fabrique l'horloge d'une lecture qui part d'un instant.
pub type ClockMaker = Arc<dyn Fn(Time) -> Arc<dyn Clock> + Send + Sync>;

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
    /// Lit `job.sequence_id` à partir de `job.at`, à l'heure de `clock`.
    /// `copy_pixels` : ramener aussi les pixels en mémoire (comme la visionneuse).
    pub fn start(
        gpu: Arc<Gpu>,
        effects: Arc<EffectRegistry>,
        job: Job,
        clock: Arc<dyn Clock>,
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
                    let mut source = StreamFrames::new();
                    let last = frame_index(fps, end - Time(1));
                    let mut n = frame_index(fps, job.at);
                    while n <= last {
                        // En retard sur l'horloge : on saute à l'heure.
                        let now = frame_index(fps, clock.now());
                        if now > n {
                            skipped.fetch_add((now - n) as u64, Ordering::Relaxed);
                            n = now;
                            if n > last {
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
                        n += 1;
                    }
                })
                .expect("impossible de lancer le fil de lecture")
        };
        Playback {
            job,
            fps,
            end,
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

    /// L'instant de lecture, jamais au-delà de la fin.
    pub fn now(&self) -> Time {
        self.clock.now().min(self.end)
    }

    /// La lecture est arrivée au bout.
    pub fn finished(&self) -> bool {
        self.clock.now() >= self.end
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
            if next.job.at > now {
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
