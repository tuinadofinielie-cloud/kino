//! L'analyse des médias de la bibliothèque, dans son propre fil (principe 3).
//!
//! Importer demande de lancer ffprobe sur chaque fichier, une vignette
//! demande ffmpeg, et même savoir si un fichier existe peut prendre du temps
//! sur un disque réseau : rien de cela ne se fait dans le fil de l'interface.
//! Le fil répond par des commandes prêtes à envoyer à la session (un import =
//! un seul undo), des vignettes et des fichiers manquants.
//!
//! Les vignettes sont gardées sur le disque (`%LOCALAPPDATA%\Kino\cache`),
//! jamais dans le projet (principe 4) : on peut tout effacer sans rien perdre.

use crate::waveform::{self, Peaks};
use kino_core::{Command, Id, MediaKind, Time};
use kino_media::MediaInfo;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

/// Taille maximale d'une vignette (elle garde les proportions du média).
pub const THUMB_W: u32 = 192;
pub const THUMB_H: u32 = 108;

/// Extensions reconnues quand on importe un dossier entier (un fichier choisi
/// un par un est toujours essayé : ffprobe décide).
pub const EXTENSIONS: &[&str] = &[
    // vidéo
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "mxf", "mts", "m2ts", "ts", "mpg", "mpeg", "wmv", "flv", "3gp",
    // son
    "wav", "mp3", "flac", "aac", "m4a", "ogg", "opus", "aif", "aiff", "wma", // images
    "jpg", "jpeg", "png", "tif", "tiff", "bmp", "webp", "gif", "heic", "exr", "tga",
];

/// Au plus autant de fichiers par dossier déposé (un dépôt du disque entier
/// par erreur ne doit pas bloquer l'analyse pendant des heures).
const MAX_FILES: usize = 2000;

/// Une vignette décodée : RGBA 8 bits, non prémultiplié.
#[derive(Clone, PartialEq, Eq)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Thumb({}×{})", self.width, self.height)
    }
}

/// Pourquoi un fichier n'a pas été importé ou relié. L'interface en fait une
/// phrase dans la langue choisie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Ce fichier est déjà dans la bibliothèque.
    AlreadyThere { path: String },
    /// ffprobe ne le lit pas (le détail vient de kino-media, en français).
    Unreadable { path: String, detail: String },
    /// Reconnexion à un fichier d'un autre type (une image pour une vidéo…).
    WrongKind { path: String, expected: MediaKind, found: MediaKind },
}

impl Problem {
    pub fn path(&self) -> &str {
        match self {
            Problem::AlreadyThere { path } | Problem::Unreadable { path, .. } | Problem::WrongKind { path, .. } => path,
        }
    }
}

/// Ce que le fil a trouvé.
#[derive(Debug)]
pub enum Found {
    /// Le résultat d'un import ou d'une reconnexion : `commands` (peut-être
    /// vide) est à envoyer à la session en un seul lot.
    Commands { commands: Vec<Command>, problems: Vec<Problem> },
    /// Le fichier `path` existe ; sa vignette, s'il en a une (pas pour un son,
    /// ni si le décodage a échoué).
    Present { path: String, thumb: Option<Thumb> },
    /// Le fichier `path` n'existe pas (ou plus).
    Missing { path: String },
    /// La forme d'onde de `path` (`None` : pas de son lisible).
    Waveform { path: String, peaks: Option<Arc<Peaks>> },
}

/// Un média manquant, candidat à la reconnexion.
#[derive(Clone, Debug)]
pub struct Lost {
    pub media_id: Id,
    pub path: String,
    pub kind: MediaKind,
}

pub(crate) enum Job {
    /// `known` : chemins déjà dans le projet (pas de doublon).
    Import {
        paths: Vec<PathBuf>,
        known: Vec<String>,
    },
    Inspect {
        path: String,
        kind: MediaKind,
    },
    Waveform {
        path: String,
    },
    /// Relier `lost` à `path` ; les autres médias manquants `others` sont
    /// cherchés dans le même dossier (un dossier déplacé se relie en une fois).
    Relink {
        lost: Lost,
        path: PathBuf,
        others: Vec<Lost>,
    },
    SetCache(Option<PathBuf>),
}

/// Le fil d'analyse. Le quitter (drop) l'arrête après le travail en cours.
pub struct Library {
    jobs: Sender<Job>,
    found: Receiver<Found>,
}

impl Library {
    /// `cache` : dossier des vignettes (`None` : rien n'est écrit sur le
    /// disque). `notify` est appelé après chaque résultat (pour redessiner).
    pub fn start(cache: Option<PathBuf>, notify: Box<dyn Fn() + Send>) -> Library {
        let (jobs, job_rx) = mpsc::channel();
        let (found_tx, found) = mpsc::channel();
        std::thread::Builder::new()
            .name("kino-bibliotheque".into())
            .spawn(move || Worker { cache, notify, out: found_tx }.run(job_rx))
            .expect("impossible de lancer le fil de la bibliothèque");
        Library { jobs, found }
    }

    pub(crate) fn sender(&self) -> Sender<Job> {
        self.jobs.clone()
    }

    pub fn set_cache(&self, dir: Option<PathBuf>) {
        let _ = self.jobs.send(Job::SetCache(dir));
    }

    /// Analyse `paths` (fichiers ou dossiers) ; un seul [`Found::Commands`] en
    /// revient, même si rien n'est importable.
    pub fn import(&self, paths: Vec<PathBuf>, known: Vec<String>) {
        let _ = self.jobs.send(Job::Import { paths, known });
    }

    /// Vérifie que `path` existe et prépare sa vignette.
    pub fn inspect(&self, path: String, kind: MediaKind) {
        let _ = self.jobs.send(Job::Inspect { path, kind });
    }

    /// Prépare la forme d'onde de `path` (après les vignettes).
    pub fn waveform(&self, path: String) {
        let _ = self.jobs.send(Job::Waveform { path });
    }

    pub fn relink(&self, lost: Lost, path: PathBuf, others: Vec<Lost>) {
        let _ = self.jobs.send(Job::Relink { lost, path, others });
    }

    /// Les résultats arrivés depuis le dernier appel.
    pub fn poll(&self) -> Vec<Found> {
        self.found.try_iter().collect()
    }

    /// Attend le prochain résultat (tests).
    pub fn wait(&self, timeout: Duration) -> Option<Found> {
        self.found.recv_timeout(timeout).ok()
    }
}

struct Worker {
    cache: Option<PathBuf>,
    notify: Box<dyn Fn() + Send>,
    out: Sender<Found>,
}

impl Worker {
    fn run(mut self, jobs: Receiver<Job>) {
        // Imports et reconnexions d'abord : c'est ce que l'utilisateur attend ;
        // les vignettes suivent.
        let mut urgent = VecDeque::new();
        let mut later = VecDeque::new();
        loop {
            let first = if urgent.is_empty() && later.is_empty() {
                match jobs.recv() {
                    Ok(job) => Some(job),
                    Err(_) => return,
                }
            } else {
                None
            };
            for job in first.into_iter().chain(jobs.try_iter()) {
                match job {
                    Job::SetCache(dir) => self.cache = dir,
                    job @ (Job::Inspect { .. } | Job::Waveform { .. }) => later.push_back(job),
                    job => urgent.push_back(job),
                }
            }
            let Some(job) = urgent.pop_front().or_else(|| later.pop_front()) else { continue };
            let found = match job {
                Job::Import { paths, known } => import(paths, &known),
                Job::Inspect { path, kind } => self.inspect(path, kind),
                Job::Waveform { path } => self.waveform(path),
                Job::Relink { lost, path, others } => relink(lost, &path, &others),
                Job::SetCache(_) => continue,
            };
            if self.out.send(found).is_err() {
                return;
            }
            (self.notify)();
        }
    }

    fn inspect(&self, path: String, kind: MediaKind) -> Found {
        let file = Path::new(&path);
        let Ok(meta) = std::fs::metadata(file) else { return Found::Missing { path } };
        if kind == MediaKind::Audio {
            return Found::Present { path, thumb: None };
        }
        let cached = self.cached(&path, &meta, "vignette");
        if let Some(thumb) = cached.as_deref().and_then(read_thumb) {
            return Found::Present { path, thumb: Some(thumb) };
        }
        let thumb = match make_thumb(file) {
            Ok(thumb) => thumb,
            Err(e) => {
                tracing::warn!("vignette de {path} impossible : {e}");
                return Found::Present { path, thumb: None };
            }
        };
        if let Some(cached) = cached {
            if let Err(e) = write_thumb(&cached, &thumb) {
                tracing::warn!("cache des vignettes : {} : {e}", cached.display());
            }
        }
        Found::Present { path, thumb: Some(thumb) }
    }
}

impl Worker {
    fn cached(&self, path: &str, meta: &std::fs::Metadata, extension: &str) -> Option<PathBuf> {
        self.cache.as_ref().map(|dir| dir.join(format!("{:016x}.{extension}", cache_key(path, meta))))
    }

    fn waveform(&self, path: String) -> Found {
        let Ok(meta) = std::fs::metadata(&path) else { return Found::Waveform { path, peaks: None } };
        let cached = self.cached(&path, &meta, "onde");
        if let Some(peaks) = cached.as_deref().and_then(|c| std::fs::read(c).ok()).and_then(|b| Peaks::from_bytes(&b)) {
            return Found::Waveform { path, peaks: Some(Arc::new(peaks)) };
        }
        let peaks = match waveform::compute(Path::new(&path)) {
            Ok(peaks) => peaks,
            Err(e) => {
                tracing::warn!("forme d'onde de {path} impossible : {e}");
                return Found::Waveform { path, peaks: None };
            }
        };
        if let Some(cached) = cached {
            if let Err(e) = write_atomic(&cached, &peaks.to_bytes()) {
                tracing::warn!("cache des formes d'onde : {} : {e}", cached.display());
            }
        }
        Found::Waveform { path, peaks: Some(Arc::new(peaks)) }
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn has_media_extension(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    EXTENSIONS.contains(&ext.as_str())
}

/// Les fichiers à importer : les fichiers donnés, et ceux des dossiers donnés
/// (sous-dossiers compris, extensions connues seulement), triés par nom.
fn expand(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in paths {
        let path = absolute(&path);
        if path.is_dir() {
            let mut found = Vec::new();
            let mut dirs = vec![path];
            while let Some(dir) = dirs.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else { continue };
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        dirs.push(p);
                    } else if has_media_extension(&p) && found.len() < MAX_FILES {
                        found.push(p);
                    }
                }
            }
            found.sort();
            files.extend(found);
        } else {
            files.push(path);
        }
    }
    files
}

fn import(paths: Vec<PathBuf>, known: &[String]) -> Found {
    let mut known: Vec<PathBuf> = known.iter().map(|p| absolute(Path::new(p))).collect();
    let mut commands = Vec::new();
    let mut problems = Vec::new();
    for path in expand(paths) {
        let shown = display(&path);
        if known.contains(&path) {
            problems.push(Problem::AlreadyThere { path: shown });
            continue;
        }
        match kino_media::probe(&path) {
            Ok(info) => {
                commands.push(Command::ImportMedia {
                    path: shown,
                    kind: info.kind,
                    duration: info.duration,
                    width: info.width,
                    height: info.height,
                    fps: info.fps,
                    has_audio: Some(info.has_audio()),
                });
                known.push(path);
            }
            Err(e) => problems.push(Problem::Unreadable { path: shown, detail: e.to_string() }),
        }
    }
    Found::Commands { commands, problems }
}

fn relink_command(lost: &Lost, path: &Path) -> Result<Command, Problem> {
    let shown = display(path);
    let info =
        kino_media::probe(path).map_err(|e| Problem::Unreadable { path: shown.clone(), detail: e.to_string() })?;
    if info.kind != lost.kind {
        return Err(Problem::WrongKind { path: shown, expected: lost.kind, found: info.kind });
    }
    Ok(Command::RelinkMedia {
        media_id: lost.media_id,
        path: shown,
        duration: info.duration,
        width: info.width,
        height: info.height,
        fps: info.fps,
        has_audio: Some(info.has_audio()),
    })
}

fn relink(lost: Lost, path: &Path, others: &[Lost]) -> Found {
    let path = absolute(path);
    let first = match relink_command(&lost, &path) {
        Ok(command) => command,
        Err(problem) => return Found::Commands { commands: Vec::new(), problems: vec![problem] },
    };
    let mut commands = vec![first];
    // Les autres fichiers manquants du même ancien dossier sont peut-être
    // dans le nouveau, sous le même nom.
    if let Some(dir) = path.parent() {
        for other in others.iter().filter(|o| o.media_id != lost.media_id) {
            let Some(name) = Path::new(&other.path).file_name() else { continue };
            let candidate = dir.join(name);
            if candidate.is_file() {
                if let Ok(command) = relink_command(other, &candidate) {
                    commands.push(command);
                }
            }
        }
    }
    Found::Commands { commands, problems: Vec::new() }
}

/// Taille de la vignette d'un média `w`×`h` : la plus grande qui tient dans
/// [`THUMB_W`]×[`THUMB_H`].
pub fn thumb_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1) as u64, h.max(1) as u64);
    let (tw, th) = if w * THUMB_H as u64 >= h * THUMB_W as u64 {
        (THUMB_W as u64, (THUMB_W as u64 * h).div_ceil(w))
    } else {
        ((THUMB_H as u64 * w).div_ceil(h), THUMB_H as u64)
    };
    (tw.max(1) as u32, th.max(1) as u32)
}

/// Où prendre l'image d'une vidéo : au dixième de sa durée (la première image
/// est souvent noire, un fondu).
fn thumb_time(info: &MediaInfo) -> Time {
    match info.duration {
        Some(d) if info.kind == MediaKind::Video => Time(d.0 / 10),
        _ => Time::ZERO,
    }
}

fn make_thumb(path: &Path) -> Result<Thumb, String> {
    let info = kino_media::probe(path).map_err(|e| e.to_string())?;
    let (Some(w), Some(h)) = (info.width, info.height) else { return Err("dimensions inconnues".into()) };
    let frame =
        kino_media::frame_at(path, &info, thumb_time(&info), Some(thumb_size(w, h))).map_err(|e| e.to_string())?;
    Ok(Thumb { width: frame.width, height: frame.height, pixels: frame.pixels })
}

/// Clé de cache : le chemin, la taille et la date de modification du fichier
/// (un fichier remplacé a une autre vignette). FNV-1a : stable d'une version
/// de Rust à l'autre, contrairement au hachage de la bibliothèque standard.
pub(crate) fn cache_key(path: &str, meta: &std::fs::Metadata) -> u64 {
    let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let bytes = path.bytes().chain(meta.len().to_le_bytes()).chain(modified.to_le_bytes());
    for byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

const MAGIC: &[u8; 4] = b"KTH1";

/// Format du cache : `KTH1`, largeur et hauteur (u32 petit-boutiste), pixels.
fn read_thumb(path: &Path) -> Option<Thumb> {
    let bytes = std::fs::read(path).ok()?;
    let header = bytes.get(..12)?;
    if &header[..4] != MAGIC {
        return None;
    }
    let width = u32::from_le_bytes(header[4..8].try_into().ok()?);
    let height = u32::from_le_bytes(header[8..12].try_into().ok()?);
    let pixels = bytes[12..].to_vec();
    (width > 0 && height > 0 && pixels.len() == width as usize * height as usize * 4).then_some(Thumb {
        width,
        height,
        pixels,
    })
}

fn write_thumb(path: &Path, thumb: &Thumb) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(12 + thumb.pixels.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&thumb.width.to_le_bytes());
    bytes.extend_from_slice(&thumb.height.to_le_bytes());
    bytes.extend_from_slice(&thumb.pixels);
    write_atomic(path, &bytes)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Écrit à côté puis renommé : une vignette à moitié écrite n'est jamais lue.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
