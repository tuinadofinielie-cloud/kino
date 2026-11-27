//! Export d'une séquence en fichier : préréglages, choix de l'encodeur,
//! rendu image par image vers ffmpeg, progression, annulation.
//!
//! Déroulé : le son est mixé d'abord dans un WAV temporaire (même mixage que
//! la lecture), puis chaque image est composée sur la carte et envoyée à
//! ffmpeg par son entrée standard, avec ce WAV en seconde entrée. Image et son
//! partent du même instant et ont la même durée : la synchronisation tient
//! par construction.
//!
//! Le fichier est écrit à côté sous un nom provisoire (`nom.partiel.mp4`, et le
//! son mixé dans `nom.partiel-son.wav`) et
//! renommé à la fin : un export annulé ou raté ne laisse rien, et n'abîme pas
//! un fichier du même nom déjà là.

mod wav;

use kino_core::{Id, Project, Sequence, Time, TICKS_PER_SECOND};
use kino_render::{
    mix_sequence, render_sequence, sample_at, EffectRegistry, Gpu, MediaSounds, StreamFrames, MIX_CHANNELS,
};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use wav::WavWriter;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    H265,
    ProRes,
    /// Une image PNG par image de la séquence, dans un dossier.
    Png,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    Aac,
    /// PCM 24 bits (ProRes) ; pour l'audio seul, WAV en flottants 32 bits.
    Pcm,
}

#[derive(Debug, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Extension du fichier, sans point ; vide pour une suite d'images (le chemin est un dossier).
    pub extension: &'static str,
    /// Taille de sortie ; `None` = celle de la séquence. L'image est réduite
    /// ou agrandie sans déformation, avec des bandes noires si les formes diffèrent.
    pub size: Option<(u32, u32)>,
    pub video: Option<VideoCodec>,
    pub audio: Option<AudioCodec>,
}

pub static PRESETS: &[Preset] = &[
    Preset {
        id: "youtube_1080p",
        name: "YouTube 1080p",
        description: "MP4 H.264 1920×1080, son AAC 320 kb/s : pour le web et les réseaux.",
        extension: "mp4",
        size: Some((1920, 1080)),
        video: Some(VideoCodec::H264),
        audio: Some(AudioCodec::Aac),
    },
    Preset {
        id: "vertical_9_16",
        name: "Vertical 9:16",
        description: "MP4 H.264 1080×1920 (Shorts, Reels, TikTok), son AAC. Une séquence horizontale y est \
                      posée avec des bandes noires : monter dans une séquence verticale pour remplir l'écran.",
        extension: "mp4",
        size: Some((1080, 1920)),
        video: Some(VideoCodec::H264),
        audio: Some(AudioCodec::Aac),
    },
    Preset {
        id: "compact_h265",
        name: "Compact H.265",
        description: "MP4 H.265 à la taille de la séquence, son AAC : environ deux fois plus petit qu'en H.264.",
        extension: "mp4",
        size: None,
        video: Some(VideoCodec::H265),
        audio: Some(AudioCodec::Aac),
    },
    Preset {
        id: "high_quality",
        name: "Haute qualité (ProRes)",
        description: "MOV ProRes 422 HQ 10 bits à la taille de la séquence, son PCM 24 bits : pour retravailler \
                      ailleurs ou archiver. Fichiers très gros.",
        extension: "mov",
        size: None,
        video: Some(VideoCodec::ProRes),
        audio: Some(AudioCodec::Pcm),
    },
    Preset {
        id: "audio_only",
        name: "Audio seul",
        description: "WAV stéréo en flottants 32 bits à la fréquence de la séquence : le mixage sans perte.",
        extension: "wav",
        size: None,
        video: None,
        audio: Some(AudioCodec::Pcm),
    },
    Preset {
        id: "png_sequence",
        name: "Suite d'images PNG",
        description: "Une image PNG par image de la séquence (frame_000000.png…) dans le dossier donné, sans son.",
        extension: "",
        size: None,
        video: Some(VideoCodec::Png),
        audio: None,
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Les encodeurs possibles d'un codec, du préféré (matériel) au repli logiciel.
pub fn encoder_candidates(codec: VideoCodec) -> &'static [&'static str] {
    match codec {
        VideoCodec::H264 => &["h264_nvenc", "h264_qsv", "h264_amf", "libx264"],
        VideoCodec::H265 => &["hevc_nvenc", "hevc_qsv", "hevc_amf", "libx265"],
        VideoCodec::ProRes => &["prores_ks"],
        VideoCodec::Png => &[],
    }
}

/// Réglages d'un encodeur : format de pixels et options de qualité.
fn encoder_settings(name: &str) -> (&'static str, &'static [&'static str]) {
    match name {
        "libx264" => ("yuv420p", &["-preset", "medium", "-crf", "18"]),
        "libx265" => ("yuv420p", &["-preset", "medium", "-crf", "22", "-tag:v", "hvc1"]),
        "h264_nvenc" => ("yuv420p", &["-preset", "p5", "-rc", "vbr", "-cq", "19", "-b:v", "0"]),
        "hevc_nvenc" => ("yuv420p", &["-preset", "p5", "-rc", "vbr", "-cq", "23", "-b:v", "0", "-tag:v", "hvc1"]),
        "h264_qsv" => ("nv12", &["-global_quality", "20"]),
        "hevc_qsv" => ("nv12", &["-global_quality", "23", "-tag:v", "hvc1"]),
        "h264_amf" => ("yuv420p", &["-quality", "quality", "-rc", "cqp", "-qp_i", "19", "-qp_p", "21"]),
        "hevc_amf" => {
            ("yuv420p", &["-quality", "quality", "-rc", "cqp", "-qp_i", "23", "-qp_p", "25", "-tag:v", "hvc1"])
        }
        "prores_ks" => ("yuv422p10le", &["-profile:v", "3", "-vendor", "apl0"]),
        _ => ("yuv420p", &[]),
    }
}

fn detected() -> &'static Mutex<HashMap<String, bool>> {
    static DETECTED: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    DETECTED.get_or_init(Mutex::default)
}

/// L'encodeur marche-t-il vraiment sur cette machine ? Annoncé par ffmpeg ne
/// suffit pas (un pilote trop ancien refuse NVENC) : on encode quelques
/// images pour voir. Réponse gardée jusqu'à la fin du programme.
pub fn encoder_works(name: &str) -> bool {
    if let Some(&known) = detected().lock().ok().and_then(|d| d.get(name).copied()).as_ref() {
        return known;
    }
    let (pix_fmt, options) = encoder_settings(name);
    let mut cmd = kino_media::ffmpeg_command();
    cmd.args(["-v", "error", "-f", "lavfi", "-i", "color=black:s=256x256:r=30:d=0.2", "-frames:v", "3"])
        .args(["-pix_fmt", pix_fmt, "-c:v", name])
        .args(options)
        .args(["-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let works = match cmd.spawn() {
        Ok(child) => wait_for(child, Duration::from_secs(20)),
        Err(_) => false,
    };
    if let Ok(mut d) = detected().lock() {
        d.insert(name.to_owned(), works);
    }
    works
}

/// Attend la fin du processus (au plus `limit`) ; vrai s'il a réussi.
fn wait_for(mut child: Child, limit: Duration) -> bool {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Les encodeurs du codec qui marchent ici, du préféré au repli.
pub fn usable_encoders(codec: VideoCodec) -> Vec<&'static str> {
    encoder_candidates(codec).iter().copied().filter(|e| encoder_works(e)).collect()
}

/// Ce qu'on exporte, et où.
#[derive(Clone, Debug)]
pub struct ExportRequest {
    /// `None` : la séquence principale.
    pub sequence_id: Option<Id>,
    pub preset: String,
    /// Fichier à écrire (dossier pour une suite d'images).
    pub path: PathBuf,
    /// Plage de la timeline ; `None` : de 0 à la fin du dernier clip.
    pub range: Option<(Time, Time)>,
    /// Encodeur vidéo ; `None` : le premier qui marche (matériel d'abord).
    pub encoder: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Mixage du son (`done` et `total` en secondes de son).
    Sound,
    /// Images composées et envoyées.
    Pictures,
    /// ffmpeg termine le fichier.
    Finishing,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    pub stage: Stage,
    pub done: u64,
    pub total: u64,
}

/// Un export réussi.
#[derive(Clone, Debug, Serialize)]
pub struct Exported {
    pub path: PathBuf,
    /// Nombre d'images (0 pour l'audio seul).
    pub frames: u64,
    pub duration: Time,
    /// Encodeur vidéo utilisé.
    pub encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Clips sautés, effets inconnus… (sans doublon).
    pub warnings: Vec<String>,
    /// Temps passé.
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExportError {
    /// Demande impossible (préréglage inconnu, séquence vide, chemin…).
    Invalid(String),
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ExportError::Invalid(m) => write!(f, "export impossible : {m}"),
            ExportError::Cancelled => write!(f, "export annulé"),
            ExportError::Failed(m) => write!(f, "l'export a échoué : {m}"),
        }
    }
}

impl std::error::Error for ExportError {}

type Res<T> = Result<T, ExportError>;

fn invalid<T>(message: impl Into<String>) -> Res<T> {
    Err(ExportError::Invalid(message.into()))
}

fn io_failed(what: &str, path: &Path, e: std::io::Error) -> ExportError {
    ExportError::Failed(format!("{what} {} : {e}", path.display()))
}

/// Numéro de l'image qui contient `t` (vers le bas) ou qui commence à `t` ou après (vers le haut).
fn frame_index(seq: &Sequence, t: Time, up: bool) -> i64 {
    let fps = seq.settings.fps;
    let unit = TICKS_PER_SECOND as i128 * fps.den as i128;
    let num = t.0 as i128 * fps.num as i128;
    (num.div_euclid(unit) + i128::from(up && num.rem_euclid(unit) != 0)) as i64
}

/// Ce qui doit disparaître si l'export ne va pas au bout : le processus
/// ffmpeg, le fichier provisoire, le WAV temporaire, les images écrites.
struct Cleanup {
    child: Option<Child>,
    files: Vec<PathBuf>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        for file in &self.files {
            remove_soon(file);
        }
    }
}

/// Supprime `file`, en réessayant un moment s'il est encore pris. Sous
/// Windows, un fichier que tenait un processus qu'on vient de tuer, ou que
/// l'antivirus ou l'indexation lisent, refuse un temps d'être supprimé :
/// sans attendre, l'annulation laissait les fichiers provisoires derrière elle.
fn remove_soon(file: &Path) {
    for _ in 0..50 {
        match std::fs::remove_file(file) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(40)),
        }
    }
    // Toujours pris après 2 s : on n'insiste pas, le test d'annulation le verra.
}

/// `nom.partiel.ext` à côté de `path`.
fn partial_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{stem}.partiel.{ext}"))
}

/// `nom.partiel-son.wav` à côté de `path` : le son mixé avant les images.
fn sound_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{stem}.partiel-son.wav"))
}

/// Les dernières lignes que ffmpeg a écrites sur sa sortie d'erreurs.
fn drain_stderr(child: &mut Child) -> Arc<Mutex<String>> {
    let text: Arc<Mutex<String>> = Arc::default();
    if let Some(mut pipe) = child.stderr.take() {
        let keep = Arc::clone(&text);
        let _ = std::thread::Builder::new().name("kino-export-erreurs".into()).spawn(move || {
            let mut all = String::new();
            let _ = pipe.read_to_string(&mut all);
            let lines: Vec<&str> = all.lines().filter(|l| !l.trim().is_empty()).collect();
            if let Ok(mut keep) = keep.lock() {
                *keep = lines[lines.len().saturating_sub(4)..].join(" / ");
            }
        });
    }
    text
}

/// Exporte selon `request`. `progress` est appelé à chaque image (et par
/// seconde de son mixée) ; mettre `cancel` à vrai arrête l'export, qui
/// renvoie alors [`ExportError::Cancelled`] sans rien laisser derrière lui.
/// Bloque jusqu'à la fin : à appeler depuis un fil de travail.
pub fn export(
    gpu: &Gpu,
    project: &Project,
    effects: &EffectRegistry,
    request: &ExportRequest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Res<Exported> {
    let started = Instant::now();
    let seq = match request.sequence_id {
        None => project.main(),
        Some(id) => match project.sequence(id) {
            Some(seq) => seq,
            None => return invalid(format!("séquence {id} introuvable")),
        },
    };
    let Some(preset) = preset(&request.preset) else {
        let ids: Vec<&str> = PRESETS.iter().map(|p| p.id).collect();
        return invalid(format!("préréglage « {} » inconnu ; au choix : {}", request.preset, ids.join(", ")));
    };
    let (start, end) = request.range.unwrap_or((Time::ZERO, seq.duration()));
    if start < Time::ZERO || end <= start {
        return invalid("plage vide : la fin doit être après le début (et le début positif)");
    }
    let (first, last) = (frame_index(seq, start, false), frame_index(seq, end, true));
    let frames = (last - first) as u64;
    let fps = seq.settings.fps;
    let (from, until) = (fps.frames_to_time(first), fps.frames_to_time(last));
    if seq.duration() == Time::ZERO && request.range.is_none() {
        return invalid("la séquence est vide : rien à exporter");
    }

    // Chemin : bonne extension, dossier créé.
    let path = std::path::absolute(&request.path).unwrap_or_else(|_| request.path.clone());
    if !preset.extension.is_empty() {
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
        if ext.as_deref() != Some(preset.extension) {
            return invalid(format!("pour « {} », le fichier doit finir par .{}", preset.name, preset.extension));
        }
    }
    let dir = if preset.extension.is_empty() {
        path.clone()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    std::fs::create_dir_all(&dir).map_err(|e| io_failed("dossier impossible à créer :", &dir, e))?;

    // Encodeur, avant tout travail : une erreur ici doit tomber tout de suite.
    let encoder = match preset.video {
        None | Some(VideoCodec::Png) => None,
        Some(codec) => {
            let candidates = encoder_candidates(codec);
            Some(match request.encoder.as_deref() {
                None | Some("auto") => match usable_encoders(codec).first() {
                    Some(e) => (*e).to_owned(),
                    None => return invalid(format!("aucun encodeur ne marche ici parmi {}", candidates.join(", "))),
                },
                Some(name) if !candidates.contains(&name) => {
                    return invalid(format!(
                        "encodeur « {name} » impossible pour ce préréglage ; au choix : auto, {}",
                        candidates.join(", ")
                    ))
                }
                Some(name) if !encoder_works(name) => {
                    let ok = usable_encoders(codec).join(", ");
                    return invalid(format!(
                        "l'encodeur {name} ne marche pas sur cette machine (pilote ?) ; ceux qui marchent : {ok}"
                    ));
                }
                Some(name) => name.to_owned(),
            })
        }
    };

    let mut cleanup = Cleanup { child: None, files: Vec::new() };
    let mut warnings: Vec<String> = Vec::new();
    let note = |w: Vec<String>, warnings: &mut Vec<String>| {
        for w in w {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
    };

    // 1. Le son, dans un WAV (le fichier final pour l'audio seul).
    let partial = if preset.extension.is_empty() { None } else { Some(partial_path(&path)) };
    let wav_path = match (preset.audio, preset.video) {
        (None, _) => None,
        (Some(_), None) => partial.clone(),
        (Some(_), Some(_)) => Some(sound_path(&path)),
    };
    if let Some(wav_path) = &wav_path {
        cleanup.files.push(wav_path.clone());
        let rate = seq.settings.sample_rate;
        let (s0, s1) = (sample_at(from, rate), sample_at(until, rate));
        let mut writer = WavWriter::create(wav_path, rate, MIX_CHANNELS as u16)
            .map_err(|e| io_failed("son temporaire impossible à écrire :", wav_path, e))?;
        let mut sounds = MediaSounds::new(256 << 20);
        let total = ((s1 - s0) as u64).div_ceil(rate as u64);
        let mut n = s0;
        let mut done = 0;
        while n < s1 {
            if cancel.load(Ordering::Relaxed) {
                return Err(ExportError::Cancelled);
            }
            let len = (s1 - n).min(rate as i64) as usize;
            let mixed = mix_sequence(project, seq.id, n, len, rate, &mut sounds)
                .map_err(|e| ExportError::Failed(e.to_string()))?;
            note(mixed.warnings, &mut warnings);
            writer.write(&mixed.samples).map_err(|e| io_failed("son temporaire impossible à écrire :", wav_path, e))?;
            n += len as i64;
            done += 1;
            progress(Progress { stage: Stage::Sound, done, total });
        }
        writer.finish().map_err(|e| io_failed("son temporaire impossible à écrire :", wav_path, e))?;
    }

    let (width, height) = preset.size.unwrap_or((seq.settings.width, seq.settings.height));
    let mut source = StreamFrames::new();
    let picture = |i: u64, source: &mut StreamFrames, warnings: &mut Vec<String>| -> Res<kino_media::Frame> {
        let t = fps.frames_to_time(first + i as i64);
        let rendered = render_sequence(gpu, project, effects, seq.id, t, 1.0, source)
            .map_err(|e| ExportError::Failed(format!("image à {:.3} s : {e}", t.as_secs())))?;
        note(rendered.warnings, warnings);
        rendered.image.to_display(gpu).download(gpu).map_err(|e| ExportError::Failed(e.to_string()))
    };

    match preset.video {
        None => {}
        // 2a. Suite d'images : écrites directement.
        Some(VideoCodec::Png) => {
            for i in 0..frames {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ExportError::Cancelled);
                }
                let frame = picture(i, &mut source, &mut warnings)?;
                let file = path.join(format!("frame_{i:06}.png"));
                cleanup.files.push(file.clone());
                kino_render::write_png(&file, &frame).map_err(|e| ExportError::Failed(e.to_string()))?;
                progress(Progress { stage: Stage::Pictures, done: i + 1, total: frames });
            }
        }
        // 2b. Vidéo : images envoyées à ffmpeg.
        Some(_) => {
            let encoder = encoder.as_deref().expect("choisi plus haut");
            let partial = partial.as_ref().expect("un fichier, pas un dossier");
            let (pix_fmt, options) = encoder_settings(encoder);
            // Tailles paires : obligatoires en 4:2:0.
            let (ow, oh) = (width.div_ceil(2) * 2, height.div_ceil(2) * 2);
            let filter = format!(
                "scale={ow}:{oh}:force_original_aspect_ratio=decrease:flags=bicubic,\
                 pad={ow}:{oh}:(ow-iw)/2:(oh-ih)/2:color=black,\
                 scale=out_color_matrix=bt709:out_range=tv,format={pix_fmt}"
            );
            let (sw, sh) = (seq.settings.width, seq.settings.height);
            let mut cmd = kino_media::ffmpeg_command();
            cmd.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
                .args(["-s", &format!("{sw}x{sh}"), "-framerate", &format!("{}/{}", fps.num, fps.den)])
                .args(["-i", "pipe:0"]);
            if let Some(wav) = &wav_path {
                cmd.arg("-i").arg(wav);
            }
            cmd.args(["-map", "0:v:0"]);
            if wav_path.is_some() {
                cmd.args(["-map", "1:a:0"]);
            }
            cmd.args(["-vf", &filter, "-c:v", encoder]).args(options).args([
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-color_range",
                "tv",
            ]);
            match preset.audio {
                Some(AudioCodec::Aac) => {
                    cmd.args(["-c:a", "aac", "-b:a", "320k"]);
                }
                Some(AudioCodec::Pcm) => {
                    cmd.args(["-c:a", "pcm_s24le"]);
                }
                None => {}
            }
            if preset.extension == "mp4" {
                cmd.args(["-movflags", "+faststart"]);
            }
            cmd.arg(partial).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
            cleanup.files.push(partial.clone());
            let mut child = cmd.spawn().map_err(|e| ExportError::Failed(format!("ffmpeg introuvable : {e}")))?;
            let errors = drain_stderr(&mut child);
            let mut stdin: ChildStdin = child.stdin.take().expect("entrée demandée");
            cleanup.child = Some(child);
            let ffmpeg_failed = |cleanup: &mut Cleanup| {
                if let Some(child) = cleanup.child.as_mut() {
                    let _ = child.wait();
                }
                let message = errors.lock().map(|s| s.clone()).unwrap_or_default();
                ExportError::Failed(if message.is_empty() { "ffmpeg s'est arrêté".into() } else { message })
            };
            for i in 0..frames {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ExportError::Cancelled);
                }
                let frame = picture(i, &mut source, &mut warnings)?;
                if stdin.write_all(&frame.pixels).is_err() {
                    drop(stdin);
                    return Err(ffmpeg_failed(&mut cleanup));
                }
                progress(Progress { stage: Stage::Pictures, done: i + 1, total: frames });
            }
            drop(stdin);
            progress(Progress { stage: Stage::Finishing, done: 0, total: 1 });
            let status = cleanup.child.as_mut().expect("lancé plus haut").wait();
            if !status.is_ok_and(|s| s.success()) {
                return Err(ffmpeg_failed(&mut cleanup));
            }
            cleanup.child = None;
        }
    }

    // 3. Le fichier provisoire prend sa place ; le reste du ménage.
    if let Some(partial) = &partial {
        std::fs::rename(partial, &path).map_err(|e| io_failed("impossible de renommer le fichier en", &path, e))?;
        cleanup.files.retain(|f| f != partial);
    }
    if preset.video == Some(VideoCodec::Png) {
        cleanup.files.clear();
    }
    drop(cleanup);
    progress(Progress { stage: Stage::Finishing, done: 1, total: 1 });
    Ok(Exported {
        path,
        frames: if preset.video.is_some() { frames } else { 0 },
        duration: until - from,
        encoder,
        width: if preset.video.is_some() { width } else { 0 },
        height: if preset.video.is_some() { height } else { 0 },
        warnings,
        seconds: started.elapsed().as_secs_f64(),
    })
}
