//! Lire les caractéristiques d'un fichier avec `ffprobe`.

use crate::tool::{self, MediaError, Res};
use kino_core::{Fps, MediaKind, Time};
use serde_json::Value;
use std::path::Path;

/// Ce qu'il faut savoir d'un média pour le monter et le décoder.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub kind: MediaKind,
    /// `None` pour une image fixe.
    pub duration: Option<Time>,
    /// Dimensions affichées, rotation comprise (une vidéo de téléphone tenu
    /// droit est plus haute que large, même si elle est stockée couchée).
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Cadence moyenne ; `None` pour une image fixe ou un son.
    pub fps: Option<Fps>,
    /// Canaux du premier flux son ; `None` s'il n'y a pas de son.
    pub audio_channels: Option<u16>,
    /// Codage des couleurs de l'image ; `None` pour un son.
    pub color: Option<ColorInfo>,
}

/// Formule qui relie le YUV stocké au RGB affiché.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMatrix {
    /// Définition standard, et photos JPEG.
    Bt601,
    /// HD et la plupart des vidéos actuelles.
    Bt709,
    /// UHD, HDR.
    Bt2020,
}

impl ColorMatrix {
    /// Nom attendu par le filtre `scale` de ffmpeg.
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            ColorMatrix::Bt601 => "bt601",
            ColorMatrix::Bt709 => "bt709",
            ColorMatrix::Bt2020 => "bt2020",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorInfo {
    pub matrix: ColorMatrix,
    /// Plage pleine (0–255) ; sinon limitée (16–235), le cas des vidéos.
    pub full_range: bool,
    /// Le fichier l'indique ; sinon c'est une déduction (taille, format).
    pub tagged: bool,
}

impl MediaInfo {
    pub fn has_audio(&self) -> bool {
        self.audio_channels.is_some()
    }
}

/// Interroge `ffprobe` sur `path`.
pub fn probe(path: &Path) -> Res<MediaInfo> {
    tool::check_exists(path)?;
    let args = ["-v", "error", "-print_format", "json", "-show_format", "-show_streams"];
    let stdout = tool::run("ffprobe", &tool::ffprobe(), args.iter().map(Path::new).chain([path]), path)?;
    let json: Value = serde_json::from_slice(&stdout).map_err(|e| MediaError::Invalid {
        path: path.into(),
        message: format!("réponse de ffprobe illisible : {e}"),
    })?;
    parse(&json).map_err(|message| MediaError::Invalid { path: path.into(), message })
}

fn parse(json: &Value) -> Result<MediaInfo, String> {
    let streams = json.get("streams").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let format_name = format.get("format_name").and_then(Value::as_str).unwrap_or("");

    let is = |s: &Value, t: &str| s.get("codec_type").and_then(Value::as_str) == Some(t);
    // Une pochette d'album dans un MP3 est un flux vidéo « attaché » : ce
    // n'est pas une vidéo.
    let video = streams
        .iter()
        .find(|s| is(s, "video") && s.pointer("/disposition/attached_pic").and_then(Value::as_i64) != Some(1));
    let audio = streams.iter().find(|s| is(s, "audio"));
    let has_audio = audio.is_some();
    // Un flux son sans nombre de canaux lisible : on suppose de la stéréo.
    let audio_channels =
        audio.map(|a| a.get("channels").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).unwrap_or(2));

    // Les images passent par les démultiplexeurs `image2` ou `*_pipe`
    // (png_pipe, jpeg_pipe, webp_pipe...).
    let is_image = format_name == "image2" || format_name.ends_with("_pipe");
    let kind = match (video, has_audio) {
        (Some(_), _) if is_image => MediaKind::Image,
        (Some(_), _) => MediaKind::Video,
        (None, true) => MediaKind::Audio,
        (None, false) => return Err("ni image ni son dans ce fichier".into()),
    };

    let duration = match kind {
        MediaKind::Image => None,
        _ => {
            let secs = number(format.get("duration"))
                .or_else(|| video.and_then(|v| number(v.get("duration"))))
                .ok_or("durée inconnue")?;
            if !secs.is_finite() || secs <= 0.0 {
                return Err(format!("durée invalide ({secs})"));
            }
            Some(Time::from_secs(secs))
        }
    };

    let (mut width, mut height) = match video {
        Some(v) => (dimension(v.get("width")), dimension(v.get("height"))),
        None => (None, None),
    };
    if video.is_some_and(|v| rotation(v).rem_euclid(180) == 90) {
        std::mem::swap(&mut width, &mut height);
    }

    let fps = match (kind, video) {
        (MediaKind::Video, Some(v)) => {
            // `avg_frame_rate` est la vraie cadence moyenne ; `r_frame_rate`
            // peut valoir la base de temps (ex. 90000/1) sur une vidéo à
            // cadence variable. On ne garde ce dernier qu'en secours.
            let fps = ratio(v.get("avg_frame_rate")).or_else(|| ratio(v.get("r_frame_rate")));
            Some(fps.ok_or("cadence d'images inconnue")?)
        }
        _ => None,
    };

    let color = video.map(|v| color_info(v, kind));
    Ok(MediaInfo { kind, duration, width, height, fps, audio_channels, color })
}

/// Codage des couleurs annoncé par le flux, ou déduit comme le font les
/// lecteurs courants : sans étiquette, ffmpeg suppose BT.601, ce qui fausse
/// les couleurs d'une vidéo HD (presque toujours en BT.709).
fn color_info(stream: &Value, kind: MediaKind) -> ColorInfo {
    let text = |key: &str| stream.get(key).and_then(Value::as_str).unwrap_or("");
    let pix_fmt = text("pix_fmt");
    let announced = match text("color_space") {
        "bt709" => Some(ColorMatrix::Bt709),
        "bt470bg" | "smpte170m" | "bt601" | "fcc" => Some(ColorMatrix::Bt601),
        "bt2020nc" | "bt2020c" => Some(ColorMatrix::Bt2020),
        _ => None,
    };
    let range = match text("color_range") {
        "pc" => Some(true),
        "tv" => Some(false),
        _ => None,
    };
    let width = dimension(stream.get("width")).unwrap_or(0);
    let height = dimension(stream.get("height")).unwrap_or(0);
    // Même règle que mpv : au-delà de la définition standard, c'est de la HD.
    let guessed = if kind == MediaKind::Video && (width >= 1280 || height > 576) {
        ColorMatrix::Bt709
    } else {
        ColorMatrix::Bt601
    };
    // Formats RGB ou JPEG (« yuvj… ») : plage pleine.
    let rgb = ["rgb", "bgr", "gbr", "argb", "abgr", "rgba", "bgra", "gray", "pal8", "ya"]
        .iter()
        .any(|p| pix_fmt.starts_with(p));
    let full_by_format = rgb || pix_fmt.starts_with("yuvj") || kind == MediaKind::Image;
    ColorInfo {
        matrix: announced.unwrap_or(guessed),
        full_range: range.unwrap_or(full_by_format),
        tagged: announced.is_some(),
    }
}

/// ffprobe écrit les nombres sous forme de texte (« 2.000000 »).
fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::String(s) => s.parse().ok(),
        v => v.as_f64(),
    }
}

fn dimension(v: Option<&Value>) -> Option<u32> {
    v?.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|&n| n > 0)
}

/// « 30000/1001 » ; « 0/0 » veut dire inconnu.
fn ratio(v: Option<&Value>) -> Option<Fps> {
    let (num, den) = v?.as_str()?.split_once('/')?;
    let (num, den) = (num.parse::<u32>().ok()?, den.parse::<u32>().ok()?);
    (num > 0 && den > 0).then(|| Fps::new(num, den))
}

/// Rotation d'affichage en degrés : matrice d'affichage (FFmpeg récent) ou
/// étiquette `rotate` (anciens fichiers).
fn rotation(stream: &Value) -> i64 {
    let from_matrix = stream
        .get("side_data_list")
        .and_then(Value::as_array)
        .and_then(|list| list.iter().find_map(|d| number(d.get("rotation"))));
    let from_tag = || number(stream.pointer("/tags/rotate"));
    from_matrix.or_else(from_tag).map_or(0, |deg| deg.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mp3_cover_art_is_not_video() {
        let info = parse(&json!({
            "format": { "format_name": "mp3", "duration": "3.5" },
            "streams": [
                { "codec_type": "audio", "channels": 1 },
                { "codec_type": "video", "width": 500, "height": 500, "disposition": { "attached_pic": 1 } }
            ]
        }))
        .unwrap();
        assert_eq!(info.kind, MediaKind::Audio);
        assert_eq!((info.width, info.fps, info.audio_channels), (None, None, Some(1)));
    }

    #[test]
    fn old_rotate_tag_swaps_dimensions() {
        let info = parse(&json!({
            "format": { "format_name": "mov,mp4", "duration": "1" },
            "streams": [{ "codec_type": "video", "width": 1920, "height": 1080,
                          "avg_frame_rate": "30000/1001", "tags": { "rotate": "270" } }]
        }))
        .unwrap();
        assert_eq!((info.width, info.height), (Some(1080), Some(1920)));
        assert_eq!(info.fps, Some(Fps::new(30000, 1001)));
    }

    #[test]
    fn color_is_read_or_guessed() {
        let video = |extra: serde_json::Value| {
            let mut s = json!({ "codec_type": "video", "width": 1920, "height": 1080, "avg_frame_rate": "25/1",
                                "pix_fmt": "yuv420p" });
            s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            parse(&json!({ "format": { "format_name": "mov,mp4", "duration": "1" }, "streams": [s] }))
                .unwrap()
                .color
                .unwrap()
        };
        let c = video(json!({}));
        assert_eq!((c.matrix, c.full_range, c.tagged), (ColorMatrix::Bt709, false, false));
        let c = video(json!({ "width": 720, "height": 576 }));
        assert_eq!(c.matrix, ColorMatrix::Bt601);
        let c = video(json!({ "color_space": "bt470bg", "color_range": "pc" }));
        assert_eq!((c.matrix, c.full_range, c.tagged), (ColorMatrix::Bt601, true, true));
        let c = video(json!({ "color_space": "bt2020nc" }));
        assert_eq!(c.matrix, ColorMatrix::Bt2020);
        assert!(video(json!({ "pix_fmt": "yuvj420p" })).full_range);
        // Une grande photo JPEG sans étiquette reste en BT.601, plage pleine.
        let photo = parse(&json!({ "format": { "format_name": "image2" },
            "streams": [{ "codec_type": "video", "width": 4000, "height": 3000, "pix_fmt": "yuvj444p" }] }))
        .unwrap();
        let c = photo.color.unwrap();
        assert_eq!((c.matrix, c.full_range), (ColorMatrix::Bt601, true));
        // Un son n'a pas de couleurs.
        let tone = parse(&json!({ "format": { "format_name": "wav", "duration": "1" },
            "streams": [{ "codec_type": "audio", "channels": 1 }] }))
        .unwrap();
        assert_eq!(tone.color, None);
    }

    #[test]
    fn unknown_avg_rate_falls_back() {
        let info = parse(&json!({
            "format": { "format_name": "matroska", "duration": "1" },
            "streams": [{ "codec_type": "video", "width": 8, "height": 8,
                          "avg_frame_rate": "0/0", "r_frame_rate": "24/1" }]
        }))
        .unwrap();
        assert_eq!(info.fps, Some(Fps::new(24, 1)));
    }
}
