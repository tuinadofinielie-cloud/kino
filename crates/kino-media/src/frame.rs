//! Extraire une image d'un média.

use crate::probe::MediaInfo;
use crate::tool::{self, MediaError, Res};
use kino_core::{Fps, MediaKind, Time, TICKS_PER_SECOND};
use std::ffi::OsString;
use std::fmt;
use std::path::Path;

/// Une image décodée : RGBA 8 bits, ligne par ligne, sans marge entre les
/// lignes. C'est le format qu'un `wgpu::Texture` Rgba8 accepte tel quel.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Frame {
    /// Pixel (x, y) en [r, g, b, a].
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }

    pub fn byte_size(&self) -> usize {
        self.pixels.len()
    }
}

// Sans ça, un `{:?}` imprimerait des millions d'octets.
impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Frame({}×{})", self.width, self.height)
    }
}

/// Numéro de l'image affichée à l'instant `t` d'un média. Interne : l'API
/// publique parle en `Time` pour pouvoir, plus tard, gérer les vidéos à
/// cadence variable (où un numéro ne se déduit plus d'une division).
///
/// Au-delà de la fin, on garde la dernière image : une timeline tolère
/// qu'un clip déborde d'une image sur la fin de sa source.
pub(crate) fn frame_index(info: &MediaInfo, t: Time) -> i64 {
    let (Some(fps), Some(duration)) = (info.fps, info.duration) else { return 0 };
    let last = (frames_ceil(fps, duration) - 1).max(0);
    frames_floor(fps, t).clamp(0, last)
}

fn frames_floor(fps: Fps, t: Time) -> i64 {
    (t.0 as i128 * fps.num as i128).div_euclid(TICKS_PER_SECOND as i128 * fps.den as i128) as i64
}

fn frames_ceil(fps: Fps, t: Time) -> i64 {
    let unit = TICKS_PER_SECOND as i128 * fps.den as i128;
    (t.0 as i128 * fps.num as i128 + unit - 1).div_euclid(unit) as i64
}

/// L'image du média `path` à l'instant `t` (position dans le média, pas sur
/// la timeline). `info` vient de [`crate::probe`] : le passer évite de
/// relancer ffprobe à chaque image. `size` redimensionne (largeur, hauteur) ;
/// `None` garde la taille d'origine.
///
/// Une image fixe renvoie la même image quel que soit `t`.
pub fn frame_at(path: &Path, info: &MediaInfo, t: Time, size: Option<(u32, u32)>) -> Res<Frame> {
    let invalid = |message: String| MediaError::Invalid { path: path.into(), message };
    if info.kind == MediaKind::Audio {
        return Err(invalid("un son n'a pas d'image".into()));
    }
    if t < Time::ZERO {
        return Err(invalid(format!("instant négatif ({:.3}s)", t.as_secs())));
    }
    let (width, height) = match size {
        Some((w, h)) if w == 0 || h == 0 => return Err(invalid(format!("taille demandée nulle ({w}×{h})"))),
        Some(size) => size,
        None => match (info.width, info.height) {
            (Some(w), Some(h)) => (w, h),
            _ => return Err(invalid("dimensions inconnues".into())),
        },
    };
    tool::check_exists(path)?;

    let index = frame_index(info, t);
    // La durée annoncée par le conteneur dépasse parfois la dernière image
    // réelle : si rien ne sort, on recule d'une image, quelques fois au plus.
    for back in 0..4 {
        let Some(index) = index.checked_sub(back).filter(|&i| i >= 0) else { break };
        let pixels = decode(path, info, index, size, width, height)?;
        if !pixels.is_empty() {
            return Ok(Frame { width, height, pixels });
        }
        if info.kind == MediaKind::Image {
            break;
        }
    }
    Err(invalid(format!("aucune image à {:.3}s", t.as_secs())))
}

/// Lance ffmpeg pour une image ; renvoie un tampon vide si ffmpeg n'a rien sorti.
fn decode(path: &Path, info: &MediaInfo, index: i64, size: Option<(u32, u32)>, w: u32, h: u32) -> Res<Vec<u8>> {
    let mut args = decode_args(path, info, index, size, w, h);
    // Une seule image ; les options de sortie vont avant le nom de la sortie.
    let at = args.len() - 1;
    args.splice(at..at, ["-frames:v", "1"].map(OsString::from));

    let pixels = tool::run("ffmpeg", &tool::ffmpeg(), &args, path)?;
    let expected = w as usize * h as usize * 4;
    if !pixels.is_empty() && pixels.len() != expected {
        return Err(MediaError::Invalid {
            path: path.into(),
            message: format!(
                "image de {} octets au lieu de {expected} ({w}×{h}) : le fichier a-t-il changé depuis son analyse ?",
                pixels.len()
            ),
        });
    }
    Ok(pixels)
}

/// Les arguments de ffmpeg pour décoder à partir de l'image `index`, en RGBA
/// (`w`×`h` si `size`), vers la sortie standard. Partagé avec `VideoStream` :
/// une image lue en flux est identique à celle de `frame_at`.
pub(crate) fn decode_args(
    path: &Path,
    info: &MediaInfo,
    index: i64,
    size: Option<(u32, u32)>,
    w: u32,
    h: u32,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-nostdin", "-v", "error"].map(OsString::from).to_vec();
    if let (MediaKind::Video, Some(fps)) = (info.kind, info.fps) {
        // Avec -ss avant -i, ffmpeg décode depuis l'image clé précédente et
        // rend la première image dont l'horodatage est ≥ à la cible. Viser
        // pile sur l'image n risque, à un arrondi près, de tomber sur n + 1 :
        // on vise donc une demi-image avant.
        let secs = (index as f64 - 0.5) * fps.den as f64 / fps.num as f64;
        args.extend(["-ss".into(), tool::secs_arg(secs.max(0.0)).into()]);
    }
    args.extend(["-i".into(), path.as_os_str().to_owned()]);
    // `V` majuscule : flux vidéo hors pochettes d'album.
    args.extend(["-map", "0:V:0"].map(OsString::from));
    // Conversion en RGB avec la bonne formule de couleur (sans étiquette,
    // ffmpeg supposerait BT.601), à la taille d'origine ; puis seulement le
    // redimensionnement, en RGB. Faire les deux d'un coup décale les couleurs
    // de quelques niveaux.
    let mut filter = String::from("format=rgba");
    if let Some(c) = info.color {
        let range = if c.full_range { "pc" } else { "tv" };
        filter = format!("scale=in_color_matrix={}:in_range={range}:out_range=pc,{filter}", c.matrix.ffmpeg_name());
    }
    if size.is_some() {
        filter += &format!(",scale={w}:{h}:flags=bicubic");
    }
    args.extend(["-vf".into(), filter.into()]);
    // Les images telles que décodées : à cadence constante, ffmpeg doublerait la
    // première image après un saut (départ une demi-image avant), et un flux
    // continu serait décalé d'une image.
    args.extend(["-fps_mode", "passthrough"].map(OsString::from));
    args.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    args
}
