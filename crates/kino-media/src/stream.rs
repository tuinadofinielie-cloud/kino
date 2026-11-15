//! Décodeurs qui restent ouverts : un processus ffmpeg qui sort les images
//! (ou le son) à la suite, pour la lecture et l'export.
//!
//! Lancer ffmpeg coûte des dizaines de millisecondes ; pour lire 25 images par
//! seconde, on le lance une fois et on lit sa sortie au fil de l'eau. Aller
//! ailleurs dans le fichier = relancer le processus (`seek`).
//!
//! Arrêt : le processus est tué quand le flux est lâché. Si Kino disparaît
//! sans le lâcher (plantage), la sortie standard de ffmpeg se ferme et il
//! s'arrête de lui-même à sa prochaine écriture.
//!
//! La lecture bloque jusqu'à ce que ffmpeg ait produit la suite : à appeler
//! depuis un fil de travail, jamais depuis celui de l'interface.

use crate::audio::{self, AudioBuffer};
use crate::frame::{self, Frame};
use crate::probe::MediaInfo;
use crate::tool::{self, MediaError, Res};
use kino_core::{MediaKind, Time, TICKS_PER_SECOND};
use std::ffi::OsString;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::{Arc, Mutex};

/// Un processus ffmpeg qui écrit sur sa sortie standard, et la dernière ligne
/// de ses messages d'erreur (lue par un petit fil, pour qu'il ne bloque jamais
/// sur un tuyau d'erreurs plein).
struct Process {
    child: Child,
    stdout: BufReader<ChildStdout>,
    stderr: Arc<Mutex<String>>,
    path: PathBuf,
}

impl Process {
    fn spawn(path: &Path, args: Vec<OsString>) -> Res<Process> {
        tool::check_exists(path)?;
        let mut child = tool::command(&tool::ffmpeg())
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| MediaError::ToolMissing("ffmpeg"))?;
        let stdout = BufReader::with_capacity(1 << 20, child.stdout.take().expect("sortie standard demandée"));
        let stderr: Arc<Mutex<String>> = Arc::default();
        if let Some(mut pipe) = child.stderr.take() {
            let last = Arc::clone(&stderr);
            let _ = std::thread::Builder::new().name("kino-ffmpeg-erreurs".into()).spawn(move || {
                let mut text = String::new();
                let _ = pipe.read_to_string(&mut text);
                if let Some(line) = text.lines().rev().find(|l| !l.trim().is_empty()) {
                    if let Ok(mut last) = last.lock() {
                        *last = line.trim().to_owned();
                    }
                }
            });
        }
        Ok(Process { child, stdout, stderr, path: path.to_path_buf() })
    }

    /// Remplit `buf` ; renvoie le nombre d'octets lus (moins à la fin du flux).
    fn read(&mut self, buf: &mut [u8]) -> Res<usize> {
        let mut done = 0;
        while done < buf.len() {
            match self.stdout.read(&mut buf[done..]) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(self.failed(e.to_string())),
            }
        }
        Ok(done)
    }

    /// L'erreur de ffmpeg s'il en a dit une, sinon `fallback`.
    fn failed(&mut self, fallback: String) -> MediaError {
        // Le fil des erreurs finit quand ffmpeg ferme son tuyau : on attend la fin.
        let _ = self.child.wait();
        let message = self.stderr.lock().map(|s| s.clone()).unwrap_or_default();
        let message = if message.is_empty() { fallback } else { message };
        MediaError::ToolFailed { tool: "ffmpeg", path: self.path.clone(), message }
    }

    fn id(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Les images d'une vidéo, à la suite, à partir d'un instant.
pub struct VideoStream {
    process: Process,
    info: MediaInfo,
    size: Option<(u32, u32)>,
    width: u32,
    height: u32,
    /// Numéro de la prochaine image qui sortira.
    next: i64,
    /// La dernière image sortie : redemandée (pause, fin du média), elle
    /// est rendue sans relancer ffmpeg.
    held: Option<(i64, Time, Frame)>,
}

impl VideoStream {
    /// Ouvre le flux sur l'image affichée à l'instant `start` du média
    /// (comme `frame_at`). `size` redimensionne ; `None` garde la taille d'origine.
    pub fn open(path: &Path, info: &MediaInfo, start: Time, size: Option<(u32, u32)>) -> Res<VideoStream> {
        let invalid = |message: String| MediaError::Invalid { path: path.into(), message };
        if info.kind != MediaKind::Video || info.fps.is_none() {
            return Err(invalid("pas une vidéo à cadence connue : utiliser frame_at".into()));
        }
        let (width, height) = match size {
            Some((w, h)) if w == 0 || h == 0 => return Err(invalid(format!("taille demandée nulle ({w}×{h})"))),
            Some(size) => size,
            None => match (info.width, info.height) {
                (Some(w), Some(h)) => (w, h),
                _ => return Err(invalid("dimensions inconnues".into())),
            },
        };
        let next = frame::frame_index(info, start.max(Time::ZERO));
        let args = frame::decode_args(path, info, next, size, width, height);
        let process = Process::spawn(path, args)?;
        Ok(VideoStream { process, info: info.clone(), size, width, height, next, held: None })
    }

    /// L'instant (dans le média) de la prochaine image qui sortira.
    pub fn position(&self) -> Time {
        self.info.fps.map_or(Time::ZERO, |fps| fps.frames_to_time(self.next))
    }

    /// Le numéro de la prochaine image.
    pub fn next_index(&self) -> i64 {
        self.next
    }

    /// La taille demandée à l'ouverture.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.size
    }

    /// L'image suivante et son instant dans le média ; `None` à la fin.
    pub fn next_frame(&mut self) -> Res<Option<(Time, Frame)>> {
        let mut pixels = vec![0; self.width as usize * self.height as usize * 4];
        let read = self.process.read(&mut pixels)?;
        if read < pixels.len() {
            // Rien du tout dès la première image : ffmpeg a échoué. Ensuite :
            // la fin du fichier (la durée annoncée dépasse parfois la dernière image).
            if read == 0 && self.held.is_none() {
                return Err(self.process.failed("aucune image".into()));
            }
            return Ok(None);
        }
        let at = self.position();
        let frame = Frame { width: self.width, height: self.height, pixels };
        self.held = Some((self.next, at, frame.clone()));
        self.next += 1;
        Ok(Some((at, frame)))
    }

    /// L'image affichée à l'instant `t` du média, et son instant. Avance
    /// dans le flux ; si `t` est derrière, ou à plus d'une seconde devant, le
    /// processus est relancé à partir de `t` (sauter des images coûterait plus
    /// cher). Au-delà de la fin du média : la dernière image, comme `frame_at`.
    pub fn frame_at(&mut self, t: Time) -> Res<(Time, Frame)> {
        let target = frame::frame_index(&self.info, t.max(Time::ZERO));
        if let Some((index, at, frame)) = &self.held {
            if *index == target {
                return Ok((*at, frame.clone()));
            }
        }
        let fps = self.info.fps.expect("vérifié à l'ouverture");
        let ahead = target - self.next;
        if ahead < 0 || ahead > (fps.num / fps.den.max(1)) as i64 {
            let path = self.process.path.clone();
            *self = VideoStream::open(&path, &self.info, t, self.size)?;
        }
        while self.next <= target {
            if self.next_frame()?.is_none() {
                break;
            }
        }
        match &self.held {
            Some((_, at, frame)) => Ok((*at, frame.clone())),
            None => Err(self.process.failed(format!("aucune image à {:.3}s", t.as_secs()))),
        }
    }

    /// Identifiant du processus ffmpeg (tests).
    pub fn process_id(&self) -> u32 {
        self.process.id()
    }
}

/// Le son d'un média, à la suite, à partir d'un instant.
pub struct AudioStream {
    process: Process,
    sample_rate: u32,
    channels: u16,
    start: Time,
    /// Instants d'échantillonnage déjà rendus depuis `start`.
    frames: u64,
}

impl AudioStream {
    /// Ouvre le son de `path` à partir de `start` (dans le média),
    /// rééchantillonné en `sample_rate` Hz sur `channels` canaux, comme `audio`.
    pub fn open(path: &Path, info: &MediaInfo, start: Time, sample_rate: u32, channels: u16) -> Res<AudioStream> {
        let invalid = |message: String| MediaError::Invalid { path: path.into(), message };
        let Some(source_channels) = info.audio_channels else {
            return Err(invalid("ce média n'a pas de son".into()));
        };
        if sample_rate == 0 || channels == 0 {
            return Err(invalid("fréquence ou nombre de canaux nul".into()));
        }
        let start = start.max(Time::ZERO);
        let args = audio::decode_args(path, start, source_channels, sample_rate, channels);
        let process = Process::spawn(path, args)?;
        Ok(AudioStream { process, sample_rate, channels, start, frames: 0 })
    }

    /// L'instant (dans le média) du prochain échantillon.
    pub fn position(&self) -> Time {
        Time(self.start.0 + (self.frames as i128 * TICKS_PER_SECOND as i128 / self.sample_rate as i128) as i64)
    }

    /// Les `frames` instants d'échantillonnage suivants. Toujours exactement
    /// cette longueur : au-delà de la fin du média, du silence.
    pub fn read(&mut self, frames: usize) -> Res<AudioBuffer> {
        let mut bytes = vec![0u8; frames * self.channels as usize * 4];
        let read = self.process.read(&mut bytes)?;
        let whole = read - read % (self.channels as usize * 4);
        let mut samples: Vec<f32> = bytes[..whole].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        samples.resize(frames * self.channels as usize, 0.0);
        self.frames += frames as u64;
        Ok(AudioBuffer { sample_rate: self.sample_rate, channels: self.channels, samples })
    }

    /// Identifiant du processus ffmpeg (tests).
    pub fn process_id(&self) -> u32 {
        self.process.id()
    }
}
