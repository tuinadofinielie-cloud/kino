//! Les proxys des vidéos du projet, fabriqués en fond (fil `kino-proxys`).
//!
//! Quand l'option est active, chaque vidéo plus grande que 960 pixels reçoit
//! une copie légère dans `%LOCALAPPDATA%\Kino\cache\proxys` (nom tiré du chemin,
//! de la taille et de la date du fichier : une vidéo modifiée a un nouveau
//! proxy). La visionneuse et la lecture prennent les proxys prêts ; l'export ne
//! les voit jamais. Effacer le dossier ne perd rien : ils seront refaits.

use kino_core::{MediaKind, Project};
use kino_media::{make_proxy, proxy_size, PROXY_SIDE};
use kino_render::{Proxy, ProxyMap};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Où en est le proxy d'une vidéo.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Waiting,
    /// En cours ; part faite, de 0 à 1.
    Building(f32),
    Ready,
    Failed(String),
}

/// Ce qu'affiche la barre d'état.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub ready: usize,
    /// Vidéos qui ont besoin d'un proxy (prêts, en attente, en cours, ratés).
    pub total: usize,
    pub failed: usize,
    /// Part faite du proxy en cours, s'il y en a un.
    pub current: Option<f32>,
}

struct Build {
    path: String,
    dest: PathBuf,
    size: (u32, u32),
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    status: HashMap<String, Status>,
    ready: Arc<ProxyMap>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Réveille `wait_idle` à chaque changement.
    changed: Condvar,
}

pub struct Proxies {
    shared: Arc<Shared>,
    jobs: Option<Sender<Build>>,
    thread: Option<JoinHandle<()>>,
    dir: Option<PathBuf>,
    enabled: bool,
    /// Annule les fabrications de la période active en cours.
    cancel: Arc<AtomicBool>,
    /// Vidéos déjà examinées pendant cette période.
    seen: HashSet<String>,
}

impl Proxies {
    /// `notify` est appelé à chaque progrès (pour redessiner).
    pub fn start(notify: Box<dyn Fn() + Send>) -> Proxies {
        let shared: Arc<Shared> = Arc::default();
        let (jobs, rx) = mpsc::channel::<Build>();
        let thread = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("kino-proxys".into())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        if !job.cancel.load(Ordering::Relaxed) {
                            build(&shared, &job, notify.as_ref());
                        }
                    }
                })
                .expect("impossible de lancer le fil des proxys")
        };
        Proxies {
            shared,
            jobs: Some(jobs),
            thread: Some(thread),
            dir: None,
            enabled: false,
            cancel: Arc::new(AtomicBool::new(true)),
            seen: HashSet::new(),
        }
    }

    /// Le dossier des proxys (`None` : aucun proxy).
    pub fn set_dir(&mut self, dir: Option<PathBuf>) {
        let enabled = self.enabled;
        self.set_enabled(false);
        self.dir = dir;
        self.set_enabled(enabled);
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Active ou coupe les proxys. Couper arrête la fabrication en cours (le
    /// fichier partiel est effacé) ; les proxys finis restent sur le disque.
    pub fn set_enabled(&mut self, on: bool) {
        if on == self.enabled {
            return;
        }
        self.enabled = on;
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(!on));
        self.seen.clear();
        let mut state = self.shared.state.lock().unwrap();
        *state = State::default();
        self.shared.changed.notify_all();
    }

    /// Examine les vidéos du projet : un proxy déjà sur le disque est pris tout
    /// de suite, les autres sont mis en fabrication. Seules les vidéos encore
    /// jamais vues coûtent quelque chose : à appeler à chaque image.
    pub fn update(&mut self, project: &Project) {
        let (true, Some(dir)) = (self.enabled, &self.dir) else { return };
        for media in &project.media {
            if media.kind != MediaKind::Video || !self.seen.insert(media.path.clone()) {
                continue;
            }
            let (Some(w), Some(h)) = (media.width, media.height) else { continue };
            let Some(size) = proxy_size(w, h, PROXY_SIDE) else { continue };
            // Un média introuvable n'a pas de proxy (il sera revu s'il est reconnecté sous ce nom).
            let Ok(meta) = std::fs::metadata(&media.path) else {
                self.seen.remove(&media.path);
                continue;
            };
            let dest = dir.join(format!("{:016x}.mp4", crate::library::cache_key(&media.path, &meta)));
            let mut state = self.shared.state.lock().unwrap();
            if dest.is_file() {
                ready(&mut state, &media.path, &dest, size);
                self.shared.changed.notify_all();
                continue;
            }
            state.status.insert(media.path.clone(), Status::Waiting);
            let job = Build { path: media.path.clone(), dest, size, cancel: Arc::clone(&self.cancel) };
            if let Some(jobs) = &self.jobs {
                let _ = jobs.send(job);
            }
        }
    }

    /// Les proxys prêts, ou `None` quand l'option est coupée. Le même `Arc`
    /// tant que rien ne change.
    pub fn ready(&self) -> Option<Arc<ProxyMap>> {
        self.enabled.then(|| Arc::clone(&self.shared.state.lock().unwrap().ready))
    }

    pub fn status(&self, path: &str) -> Option<Status> {
        self.shared.state.lock().unwrap().status.get(path).cloned()
    }

    pub fn progress(&self) -> Progress {
        let state = self.shared.state.lock().unwrap();
        let mut progress = Progress { total: state.status.len(), ..Progress::default() };
        for status in state.status.values() {
            match status {
                Status::Ready => progress.ready += 1,
                Status::Failed(_) => progress.failed += 1,
                Status::Building(part) => progress.current = Some(*part),
                Status::Waiting => {}
            }
        }
        progress
    }

    /// Attend que plus rien ne soit en attente ni en cours (tests). Faux si le
    /// délai est dépassé.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.state.lock().unwrap();
        loop {
            let busy = state.status.values().any(|s| matches!(s, Status::Waiting | Status::Building(_)));
            if !busy {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            state = self.shared.changed.wait_timeout(state, left).unwrap().0;
        }
    }
}

impl Drop for Proxies {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn ready(state: &mut State, path: &str, dest: &Path, (width, height): (u32, u32)) {
    state.status.insert(path.to_owned(), Status::Ready);
    let mut map = (*state.ready).clone();
    map.insert(path.to_owned(), Proxy { path: dest.to_path_buf(), width, height });
    state.ready = Arc::new(map);
}

/// Fabrique un proxy ; les statuts d'une période coupée entre-temps ne sont pas touchés.
fn build(shared: &Shared, job: &Build, notify: &dyn Fn()) {
    let set = |status: Status| {
        if job.cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut state = shared.state.lock().unwrap();
        if let Status::Ready = status {
            ready(&mut state, &job.path, &job.dest, job.size);
        } else {
            state.status.insert(job.path.clone(), status);
        }
        shared.changed.notify_all();
        drop(state);
        notify();
    };
    set(Status::Building(0.0));
    let started = Instant::now();
    if let Some(dir) = job.dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let result = kino_media::probe(Path::new(&job.path)).and_then(|info| {
        let mut last = Instant::now();
        make_proxy(Path::new(&job.path), &info, &job.dest, job.size, &job.cancel, &mut |part| {
            // Pas plus de quatre fois par seconde : chaque progrès redessine la fenêtre.
            if last.elapsed() >= Duration::from_millis(250) {
                last = Instant::now();
                set(Status::Building(part));
            }
        })
    });
    match result {
        Ok(()) => {
            tracing::info!("proxy de {} prêt en {:.1} s", job.path, started.elapsed().as_secs_f64());
            set(Status::Ready);
        }
        Err(_) if job.cancel.load(Ordering::Relaxed) => {}
        Err(e) => {
            tracing::warn!("proxy de {} impossible : {e}", job.path);
            set(Status::Failed(e.to_string()));
        }
    }
}
