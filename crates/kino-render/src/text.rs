//! Le générateur de texte : mise en forme par `cosmic-text` (polices du
//! système, ligatures, écritures de droite à gauche), rastérisation des
//! glyphes sur le processeur, contour calculé par une transformée de distance.
//!
//! Le résultat est une image sRGB à alpha droit, de la taille de la boîte du
//! texte à l'échelle du rendu (un texte reste net dans un aperçu réduit comme
//! en pleine taille), que la composition pose comme n'importe quelle image.
//! Les images faites sont gardées : un titre fixe n'est rastérisé qu'une fois.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight, Wrap};
use kino_core::{Clip, Color, Time, Value};
use kino_media::Frame;
use std::sync::{Arc, Mutex, OnceLock};

/// Ce qu'il faut pour dessiner un texte, tiré des propriétés du clip à un instant.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub text: String,
    /// Vide : la police par défaut du système.
    pub font: String,
    /// Taille en pixels de la séquence.
    pub size: f64,
    pub weight: f64,
    pub italic: bool,
    /// 0 à gauche, 0,5 au centre, 1 à droite.
    pub align: f64,
    pub line_height: f64,
    /// En pixels de la séquence.
    pub letter_spacing: f64,
    pub reveal: f64,
    pub color: Color,
    /// En pixels de la séquence.
    pub outline_width: f64,
    pub outline_color: Color,
}

impl TextStyle {
    /// Le style d'un clip de texte à l'instant `t` (relatif au début du clip).
    pub fn of(clip: &Clip, t: Time) -> TextStyle {
        let number = |name: &str| match clip.prop(name, t) {
            Some(Value::Number(n)) => n,
            _ => 0.0,
        };
        let text = |name: &str| match clip.prop(name, t) {
            Some(Value::Text(s)) => s,
            _ => String::new(),
        };
        let color = |name: &str| match clip.prop(name, t) {
            Some(Value::Color(c)) => c,
            _ => Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
        };
        TextStyle {
            text: text("text"),
            font: text("font"),
            size: number("font_size"),
            weight: number("weight"),
            italic: text("style") == "italic",
            align: match text("align").as_str() {
                "left" => 0.0,
                "right" => 1.0,
                _ => 0.5,
            },
            line_height: number("line_height"),
            letter_spacing: number("letter_spacing"),
            reveal: number("reveal"),
            color: color("color"),
            outline_width: number("outline_width"),
            outline_color: color("outline_color"),
        }
    }
}

/// Un texte rastérisé.
pub struct TextImage {
    /// sRGB, alpha droit ; `None` si rien n'est visible (texte vide, `reveal` à 0).
    pub frame: Option<Arc<Frame>>,
    /// Taille occupée en pixels de la séquence (la boîte du texte et sa marge).
    pub width: f64,
    pub height: f64,
    /// Police demandée mais absente (remplacée par celle par défaut).
    pub missing_font: Option<String>,
}

struct Fonts {
    system: FontSystem,
    swash: SwashCache,
}

fn fonts() -> &'static Mutex<Fonts> {
    static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();
    FONTS.get_or_init(|| Mutex::new(Fonts { system: FontSystem::new(), swash: SwashCache::new() }))
}

/// Ajoute une police (le contenu d'un fichier `.ttf` ou `.otf`) à celles du
/// système, pour ce processus. Les tests s'en servent pour ne pas dépendre des
/// polices installées.
pub fn add_font(data: Vec<u8>) {
    let mut fonts = fonts().lock().unwrap_or_else(|e| e.into_inner());
    fonts.system.db_mut().load_font_data(data);
}

/// La police existe-t-elle (nom de famille, sans tenir compte de la casse) ?
fn has_family(system: &FontSystem, name: &str) -> bool {
    system.db().faces().any(|face| face.families.iter().any(|(family, _)| family.eq_ignore_ascii_case(name)))
}

const CACHE: usize = 48;

type Key = (String, u64);
/// Les derniers textes rastérisés, le plus récent à la fin.
type Cache = Vec<(Key, Arc<Rasterized>)>;

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

struct Rasterized {
    frame: Option<Arc<Frame>>,
    width: u32,
    height: u32,
    missing_font: Option<String>,
}

/// Rastérise `style` à `scale` pixels d'image par pixel de la séquence.
pub fn rasterize(style: &TextStyle, scale: f64) -> TextImage {
    let scale = scale.max(1e-3);
    let key: Key = (format!("{style:?}"), scale.to_bits());
    let found = {
        let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
        cache.iter().position(|(k, _)| *k == key).map(|i| {
            let entry = cache.remove(i);
            let value = Arc::clone(&entry.1);
            cache.push(entry);
            value
        })
    };
    let raster = found.unwrap_or_else(|| {
        let raster = Arc::new(draw(style, scale));
        let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= CACHE {
            cache.remove(0);
        }
        cache.push((key, Arc::clone(&raster)));
        raster
    });
    TextImage {
        frame: raster.frame.clone(),
        width: raster.width as f64 / scale,
        height: raster.height as f64 / scale,
        missing_font: raster.missing_font.clone(),
    }
}

fn draw(style: &TextStyle, scale: f64) -> Rasterized {
    let mut guard = fonts().lock().unwrap_or_else(|e| e.into_inner());
    let Fonts { system, swash } = &mut *guard;

    let size = (style.size * scale).max(0.5) as f32;
    let missing_font = (!style.font.is_empty() && !has_family(system, &style.font)).then(|| style.font.clone());
    let family =
        if style.font.is_empty() || missing_font.is_some() { Family::SansSerif } else { Family::Name(&style.font) };
    let attrs = Attrs::new()
        .family(family)
        .weight(Weight(style.weight.clamp(1.0, 1000.0).round() as u16))
        .style(if style.italic { Style::Italic } else { Style::Normal })
        .letter_spacing((style.letter_spacing * scale) as f32 / size);
    let line_height = (style.line_height as f32 * size).max(1.0);
    let mut buffer = Buffer::new(system, Metrics::new(size, line_height));
    buffer.set_wrap(Wrap::None);
    buffer.set_size(None, None);
    buffer.set_text(&style.text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(system, false);

    // Les caractères visibles (`reveal`), comptés sur tout le texte, lignes comprises.
    let lines: Vec<&str> = style.text.lines().collect();
    let total: usize = lines.iter().map(|l| l.chars().count()).sum();
    let visible = (style.reveal.clamp(0.0, 1.0) * total as f64).round() as usize;
    let mut before = Vec::with_capacity(lines.len());
    let mut sum = 0;
    for line in &lines {
        before.push(sum);
        sum += line.chars().count();
    }

    // La boîte logique : la plus longue ligne, et toutes les lignes.
    let runs: Vec<_> = buffer.layout_runs().collect();
    let box_w = runs.iter().map(|r| r.line_w).fold(0.0f32, f32::max);
    let box_h = runs.len() as f32 * line_height;
    let outline = (style.outline_width * scale) as f32;

    // La couverture de chaque glyphe visible, dans une grille provisoire assez grande
    // pour les débordements (italiques, accents) ; recadrée ensuite autour de la boîte.
    let margin = (size * 0.5 + outline).ceil() as i32 + 2;
    let (gw, gh) = (box_w.ceil() as i32 + 2 * margin, box_h.ceil() as i32 + 2 * margin);
    let mut cover = vec![0f32; (gw.max(1) * gh.max(1)) as usize];
    let mut ink: Option<(i32, i32, i32, i32)> = None;
    for run in &runs {
        let shift = ((box_w - run.line_w) * style.align as f32).round();
        let line = lines.get(run.line_i).copied().unwrap_or("");
        let first = before.get(run.line_i).copied().unwrap_or(0);
        for glyph in run.glyphs {
            let index = first + line.get(..glyph.start).map_or(0, |s| s.chars().count());
            if index >= visible {
                continue;
            }
            let physical = glyph.physical((margin as f32 + shift, margin as f32 + run.line_y), 1.0);
            swash.with_pixels(system, physical.cache_key, cosmic_text::Color(0xFF_FF_FF_FF), |x, y, color| {
                let (px, py) = (physical.x + x, physical.y + y);
                if px < 0 || py < 0 || px >= gw || py >= gh {
                    return;
                }
                let a = color.a() as f32 / 255.0;
                if a <= 0.0 {
                    return;
                }
                let cell = &mut cover[(py * gw + px) as usize];
                *cell = (*cell + a).min(1.0);
                ink = Some(match ink {
                    None => (px, py, px, py),
                    Some((x0, y0, x1, y1)) => (x0.min(px), y0.min(py), x1.max(px), y1.max(py)),
                });
            });
        }
    }
    drop(guard);

    // L'image : la boîte logique, agrandie du même côté et de l'autre pour garder son
    // centre (le point d'ancrage), assez pour l'encre et le contour.
    let pad = outline.ceil() as i32 + 1;
    let (bx0, by0, bx1, by1) = (margin, margin, margin + box_w.ceil() as i32, margin + box_h.ceil() as i32);
    let (mut ex, mut ey) = (pad, pad);
    if let Some((x0, y0, x1, y1)) = ink {
        ex = ex.max(bx0 - x0 + pad).max(x1 + 1 - bx1 + pad);
        ey = ey.max(by0 - y0 + pad).max(y1 + 1 - by1 + pad);
    }
    let (x0, y0) = (bx0 - ex, by0 - ey);
    let (w, h) = ((bx1 - bx0 + 2 * ex).max(1) as u32, (by1 - by0 + 2 * ey).max(1) as u32);
    let at = |x: i32, y: i32| -> f32 {
        let (gx, gy) = (x + x0, y + y0);
        if gx < 0 || gy < 0 || gx >= gw || gy >= gh {
            0.0
        } else {
            cover[(gy * gw + gx) as usize]
        }
    };
    let fill: Vec<f32> =
        (0..h as i32).flat_map(|y| (0..w as i32).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();

    let frame = ink.map(|_| {
        let stroke = (outline > 0.0).then(|| stroke(&fill, w as usize, h as usize, outline));
        Arc::new(paint(&fill, stroke.as_deref(), w, h, style.color, style.outline_color))
    });
    Rasterized { frame, width: w, height: h, missing_font }
}

/// La couverture du contour : tout ce qui est à moins de `radius` pixels d'un
/// point de la lettre, avec un bord adouci d'un pixel.
fn stroke(fill: &[f32], w: usize, h: usize, radius: f32) -> Vec<f32> {
    let inside: Vec<f32> = fill.iter().map(|&a| if a >= 0.5 { 0.0 } else { f32::INFINITY }).collect();
    let squared = distance_squared(&inside, w, h);
    squared
        .iter()
        .zip(fill)
        .map(|(&d2, &f)| {
            let d = d2.sqrt();
            ((radius + 0.5 - d).clamp(0.0, 1.0)).max(f)
        })
        .collect()
}

/// Transformée de distance euclidienne exacte (Felzenszwalb et Huttenlocher) :
/// le carré de la distance au point nul le plus proche, ligne puis colonne.
fn distance_squared(grid: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = grid.to_vec();
    let mut column = vec![0f32; h];
    let mut result = vec![0f32; w.max(h)];
    for x in 0..w {
        for y in 0..h {
            column[y] = out[y * w + x];
        }
        one_dimension(&column, &mut result[..h]);
        for y in 0..h {
            out[y * w + x] = result[y];
        }
    }
    let mut row = vec![0f32; w];
    for y in 0..h {
        row.copy_from_slice(&out[y * w..(y + 1) * w]);
        one_dimension(&row, &mut result[..w]);
        out[y * w..(y + 1) * w].copy_from_slice(&result[..w]);
    }
    out
}

fn one_dimension(f: &[f32], d: &mut [f32]) {
    let n = f.len();
    let mut v = vec![0usize; n];
    let mut z = vec![0f32; n + 1];
    let mut k = 0usize;
    let mut started = false;
    for q in 0..n {
        if f[q].is_infinite() {
            continue;
        }
        if !started {
            v[0] = q;
            z[0] = f32::NEG_INFINITY;
            z[1] = f32::INFINITY;
            started = true;
            continue;
        }
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            if s <= z[k] {
                // k == 0 : la parabole de q recouvre tout.
                v[0] = q;
                z[1] = f32::INFINITY;
                break;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f32::INFINITY;
            break;
        }
    }
    if !started {
        d.iter_mut().for_each(|x| *x = f32::INFINITY);
        return;
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k];
        let dq = q as f32 - p as f32;
        *out = dq * dq + f[p];
    }
}

/// Le texte par-dessus son contour, en sRGB à alpha droit.
fn paint(fill: &[f32], stroke: Option<&[f32]>, w: u32, h: u32, color: Color, outline: Color) -> Frame {
    let channel = |c: f64| c.clamp(0.0, 1.0) as f32;
    let (fc, fa) = ([channel(color.r), channel(color.g), channel(color.b)], channel(color.a));
    let (oc, oa) = ([channel(outline.r), channel(outline.g), channel(outline.b)], channel(outline.a));
    let mut pixels = Vec::with_capacity(fill.len() * 4);
    for (i, &f) in fill.iter().enumerate() {
        let top = f * fa;
        let under = stroke.map_or(0.0, |s| s[i]) * oa;
        let alpha = top + under * (1.0 - top);
        let rgb: [f32; 3] = if alpha > 0.0 {
            std::array::from_fn(|c| (fc[c] * top + oc[c] * under * (1.0 - top)) / alpha)
        } else {
            [0.0; 3]
        };
        for v in rgb {
            pixels.push((v * 255.0).round() as u8);
        }
        pixels.push((alpha * 255.0).round() as u8);
    }
    Frame { width: w, height: h, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_transform_is_exact() {
        // Un seul point nul au milieu d'une grille 5×3.
        let (w, h) = (5, 3);
        let mut grid = vec![f32::INFINITY; w * h];
        grid[w + 2] = 0.0;
        let d = distance_squared(&grid, w, h);
        assert_eq!(d[w + 2], 0.0);
        assert_eq!(d[w], 4.0);
        assert_eq!(d[0], 5.0);
        assert_eq!(d[2 * w + 4], 5.0);
        // Aucun point nul : tout à l'infini.
        assert!(distance_squared(&[f32::INFINITY; 4], 2, 2).iter().all(|d| d.is_infinite()));
    }

    #[test]
    fn the_outline_surrounds_the_letter() {
        let (w, h) = (9, 9);
        let mut fill = vec![0.0; w * h];
        fill[4 * w + 4] = 1.0;
        let s = stroke(&fill, w, h, 2.0);
        assert_eq!(s[4 * w + 4], 1.0);
        assert_eq!(s[4 * w + 5], 1.0, "à 1 pixel : dans le contour");
        assert_eq!(s[4 * w + 6], 0.5, "à 2 pixels : le bord, adouci");
        assert_eq!(s[4 * w + 7], 0.0, "à 3 pixels : dehors");
        assert_eq!(s[0], 0.0);
    }
}
