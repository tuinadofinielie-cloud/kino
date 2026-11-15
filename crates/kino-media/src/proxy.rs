//! Les proxys : une copie légère d'une vidéo (petite, H.264, une image clé
//! toutes les 12 images), pour lire et parcourir sans décoder l'original.
//!
//! Le proxy garde exactement les images de l'original, aux mêmes instants
//! (même cadence, pas d'image ajoutée ni retirée) : l'image n du proxy est
//! l'image n de la source, en plus petit. On s'en sert pour regarder,
//! jamais pour l'export.

use crate::probe::MediaInfo;
use crate::tool::{self, MediaError, Res};
use kino_core::MediaKind;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

/// Plus grand côté d'un proxy, en pixels.
pub const PROXY_SIDE: u32 = 960;

/// Écart entre deux images clés du proxy : un saut décode au plus 11 images.
pub const PROXY_KEYFRAMES: u32 = 12;

/// Taille du proxy d'une image `w`×`h` qui tient dans `side` pixels (côtés
/// pairs, proportions gardées). `None` : l'original est déjà assez petit.
pub fn proxy_size(w: u32, h: u32, side: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 || (w <= side && h <= side) {
        return None;
    }
    let k = side as f64 / w.max(h) as f64;
    let even = |v: u32| (((v as f64 * k / 2.0).round() as u32) * 2).max(2);
    Some((even(w), even(h)))
}

/// Fabrique le proxy de `source` dans `dest` (un `.mp4`), à la taille `size`.
/// Le fichier est écrit à côté (`.partiel.mp4`) puis renommé : un proxy qui
/// existe est toujours complet. `progress` reçoit la part faite (0 à 1).
/// `cancel` arrête ffmpeg et efface le fichier partiel.
pub fn make_proxy(
    source: &Path,
    info: &MediaInfo,
    dest: &Path,
    size: (u32, u32),
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Res<()> {
    let invalid = |message: String| MediaError::Invalid { path: source.into(), message };
    if info.kind != MediaKind::Video {
        return Err(invalid("seule une vidéo a un proxy".into()));
    }
    if size.0 < 2 || size.1 < 2 || size.0 % 2 == 1 || size.1 % 2 == 1 {
        return Err(invalid(format!("taille de proxy impossible ({}×{})", size.0, size.1)));
    }
    tool::check_exists(source)?;
    let partial = partial_path(dest);
    let result = encode(source, info, &partial, size, cancel, progress);
    match result {
        Ok(()) => std::fs::rename(&partial, dest).map_err(|e| invalid(format!("proxy non renommé : {e}"))),
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            Err(e)
        }
    }
}

fn partial_path(dest: &Path) -> PathBuf {
    let stem = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dest.with_file_name(format!("{stem}.partiel.mp4"))
}

fn encode(
    source: &Path,
    info: &MediaInfo,
    partial: &Path,
    (w, h): (u32, u32),
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Res<()> {
    // Lire la source avec sa vraie formule de couleur, écrire en BT.709 « TV »,
    // étiqueté : le proxy se décode ensuite comme n'importe quelle vidéo HD.
    let input = match info.color {
        Some(c) => {
            format!("in_color_matrix={}:in_range={}:", c.matrix.ffmpeg_name(), if c.full_range { "pc" } else { "tv" })
        }
        None => String::new(),
    };
    let filter = format!("scale={w}:{h}:{input}out_color_matrix=bt709:out_range=tv:flags=bicubic,format=yuv420p");
    let gop = PROXY_KEYFRAMES.to_string();
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    args.extend(
        ["-nostdin", "-v", "error", "-nostats", "-progress", "pipe:1", "-stats_period", "0.25", "-y"].map(Into::into),
    );
    args.extend(["-i".into(), source.as_os_str().to_owned()]);
    args.extend(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf"].map(Into::into));
    args.push(filter.into());
    // Les images telles quelles : ni doublée ni sautée (voir `frame::decode_args`).
    args.extend(["-fps_mode", "passthrough"].map(Into::into));
    args.extend(
        ["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-g", &gop, "-keyint_min", &gop].map(Into::into),
    );
    args.extend(["-sc_threshold", "0", "-bf", "0"].map(Into::into));
    args.extend(
        ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]
            .map(Into::into),
    );
    args.extend(["-movflags", "+faststart", "-f", "mp4"].map(Into::into));
    args.push(partial.as_os_str().to_owned());

    let mut child = tool::command(&tool::ffmpeg())
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| MediaError::ToolMissing("ffmpeg"))?;
    // Le stderr est lu à part : plein, il bloquerait ffmpeg.
    let mut stderr = child.stderr.take().expect("stderr demandé");
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stderr.read_to_end(&mut text);
        text
    });
    let total = info.duration.map(|d| d.as_secs()).filter(|&d| d > 0.0);
    let stdout = child.stdout.take().expect("stdout demandé");
    let mut cancelled = false;
    for line in BufReader::new(stdout).lines() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let Ok(line) = line else { break };
        if let (Some(us), Some(total)) = (line.strip_prefix("out_time_us="), total) {
            if let Ok(us) = us.trim().parse::<f64>() {
                progress(((us / 1e6) / total).clamp(0.0, 1.0) as f32);
            }
        }
    }
    if cancelled || cancel.load(Ordering::Relaxed) {
        let _ = child.kill();
        let _ = child.wait();
        let _ = errors.join();
        return Err(MediaError::Invalid { path: source.into(), message: "proxy annulé".into() });
    }
    let status = child.wait().map_err(|_| MediaError::ToolMissing("ffmpeg"))?;
    let stderr = errors.join().unwrap_or_default();
    if !status.success() {
        return Err(MediaError::ToolFailed {
            tool: "ffmpeg",
            path: source.into(),
            message: tool::stderr_tail(&stderr),
        });
    }
    progress(1.0);
    Ok(())
}
