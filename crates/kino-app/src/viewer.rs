//! Le rendu de la visionneuse, dans son propre fil (principe 3).
//!
//! Composer une image demande de décoder les médias (des dizaines de ms avec
//! ffmpeg) : l'interface envoie une demande et continue de se dessiner. Le fil
//! ne garde que la dernière demande arrivée : quand on fait glisser la tête de
//! lecture, les positions intermédiaires sont sautées au lieu de s'accumuler.

use kino_core::{Fps, Id, Project, Time, TICKS_PER_SECOND};
use kino_render::{DisplayImage, EffectRegistry, Effects, FrameSource, Gpu, MediaFrames, ProxyFrames, ProxyMap};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Résolution de l'aperçu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preview {
    #[default]
    Full,
    Half,
    Quarter,
}

impl Preview {
    pub const ALL: [Preview; 3] = [Preview::Full, Preview::Half, Preview::Quarter];

    pub fn scale(self) -> f64 {
        match self {
            Preview::Full => 1.0,
            Preview::Half => 0.5,
            Preview::Quarter => 0.25,
        }
    }

    /// Clé du texte affiché (voir `i18n`).
    pub fn key(self) -> &'static str {
        match self {
            Preview::Full => "preview.full",
            Preview::Half => "preview.half",
            Preview::Quarter => "preview.quarter",
        }
    }
}

/// Une image à rendre.
#[derive(Clone)]
pub struct Job {
    pub project: Arc<Project>,
    /// Révision de l'instantané : deux demandes de même révision voient le même projet.
    pub revision: u64,
    pub sequence_id: Id,
    pub at: Time,
    pub preview: Preview,
    /// Les proxys à utiliser à la place des originaux (`None` : les originaux).
    pub proxies: Option<Arc<ProxyMap>>,
}

impl Job {
    /// Les images de `frames`, prises dans les proxys de la demande s'il y en a.
    pub fn frames<'a>(&self, frames: &'a mut dyn FrameSource) -> ProxyFrames<'a> {
        ProxyFrames::new(frames, self.proxies.clone().unwrap_or_default())
    }

    /// Même image : même instantané (le même `Arc`, car les révisions
    /// repartent de zéro quand on ouvre un autre projet), même instant, même
    /// aperçu, mêmes proxys.
    fn same_as(&self, other: &Job) -> bool {
        let same_proxies = match (&self.proxies, &other.proxies) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        Arc::ptr_eq(&self.project, &other.project)
            && same_proxies
            && (self.revision, self.sequence_id, self.at, self.preview)
                == (other.revision, other.sequence_id, other.at, other.preview)
    }
}

/// Le résultat d'une demande.
pub struct Shown {
    pub job: Job,
    /// L'image, sur la carte.
    pub image: DisplayImage,
    /// Ses pixels en mémoire, si on les a demandés (affichage sans carte partagée).
    pub pixels: Option<Vec<u8>>,
    /// Ce qui n'a pas pu figurer dans l'image (média illisible…).
    pub warnings: Vec<String>,
    /// Durée du rendu.
    pub elapsed: Duration,
}

pub enum Outcome {
    Shown(Shown),
    Failed { job: Job, message: String },
}

/// Côté interface : envoyer des demandes, lire les images.
pub struct Viewer {
    jobs: Option<Sender<Job>>,
    results: Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
    last: Option<Job>,
    effects: Arc<Effects>,
    /// Le registre avec lequel la dernière demande a été rendue.
    last_generation: u64,
}

impl Viewer {
    /// `copy_pixels` : ramener aussi chaque image en mémoire (quand l'interface
    /// ne dessine pas sur la même carte). `notify` est appelé après chaque image.
    pub fn start(gpu: Arc<Gpu>, effects: Arc<Effects>, copy_pixels: bool, notify: Box<dyn Fn() + Send>) -> Viewer {
        let shared = Arc::clone(&effects);
        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (out_tx, out_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("kino-visionneuse".into())
            .spawn(move || {
                // Cache des images décodées : 512 Mo, une vingtaine d'images 4K.
                let mut frames = MediaFrames::new(512 << 20);
                while let Ok(mut job) = job_rx.recv() {
                    // Seule la dernière demande compte.
                    while let Ok(newer) = job_rx.try_recv() {
                        job = newer;
                    }
                    let outcome = render(&gpu, &effects.current(), &mut frames, job, copy_pixels);
                    if out_tx.send(outcome).is_err() {
                        break;
                    }
                    notify();
                }
            })
            .expect("impossible de lancer le fil de la visionneuse");
        let last_generation = shared.generation();
        Viewer {
            jobs: Some(job_tx),
            results: out_rx,
            thread: Some(thread),
            last: None,
            effects: shared,
            last_generation,
        }
    }

    /// Demande une image, sauf si c'est la même que la précédente avec les
    /// mêmes effets (un effet remplacé par un agent fait refaire l'image).
    pub fn request(&mut self, job: Job) {
        let generation = self.effects.generation();
        if generation == self.last_generation && self.last.as_ref().is_some_and(|last| last.same_as(&job)) {
            return;
        }
        self.last_generation = generation;
        if let Some(tx) = &self.jobs {
            let _ = tx.send(job.clone());
        }
        self.last = Some(job);
    }

    /// La plus récente des images arrivées depuis le dernier appel.
    pub fn poll(&self) -> Option<Outcome> {
        self.results.try_iter().last()
    }

    /// Attend la prochaine image (tests).
    pub fn wait(&self, timeout: Duration) -> Option<Outcome> {
        self.results.recv_timeout(timeout).ok()
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn render(gpu: &Gpu, effects: &EffectRegistry, frames: &mut MediaFrames, job: Job, copy: bool) -> Outcome {
    let started = Instant::now();
    let mut frames = job.frames(frames);
    let rendered = kino_render::render_sequence(
        gpu,
        &job.project,
        effects,
        job.sequence_id,
        job.at,
        job.preview.scale(),
        &mut frames,
    );
    drop(frames);
    let rendered = match rendered {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("rendu de la visionneuse impossible : {e}");
            return Outcome::Failed { job, message: e.to_string() };
        }
    };
    let image = rendered.image.to_display(gpu);
    let pixels = if copy {
        match image.download(gpu) {
            Ok(frame) => Some(frame.pixels),
            Err(e) => return Outcome::Failed { job, message: e.to_string() },
        }
    } else {
        None
    };
    let elapsed = started.elapsed();
    tracing::debug!("visionneuse : {} à {:?} en {elapsed:?}", job.sequence_id, job.at);
    Outcome::Shown(Shown { job, image, pixels, warnings: rendered.warnings, elapsed })
}

/// `hh:mm:ss:ii` (heures, minutes, secondes, image dans la seconde). Pour les
/// cadences fractionnaires (29,97…), on compte à la cadence entière la plus
/// proche, comme le timecode sans saut d'images.
pub fn timecode(t: Time, fps: Fps) -> String {
    let frames = (t.0.max(0) as i128 * fps.num as i128 / (TICKS_PER_SECOND as i128 * fps.den as i128)) as i64;
    let rate = ((fps.num as f64 / fps.den as f64).round() as i64).max(1);
    let (seconds, frame) = (frames / rate, frames % rate);
    format!("{:02}:{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60, frame)
}
