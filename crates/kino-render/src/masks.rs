//! Masques et caches de piste : les données envoyées aux shaders `mask.wgsl`
//! et `matte.wgsl`. Le calcul de la couverture se fait sur la carte ; ici, on
//! aplatit les tracés de Bézier en segments et on range les masques.

use crate::compose::uniform;
use crate::gpu::{view, Gpu, Res};
use crate::image::Image;
use kino_core::{Clip, MaskMode, MaskShape, PathPoint, Point, Time, Value};
use wgpu::util::DeviceExt;

/// Morceaux droits par courbe de Bézier : à 1080p, l'écart à la vraie courbe
/// reste sous le pixel pour des poignées de quelques centaines de pixels.
const STEPS: usize = 24;

/// Le tracé fermé en segments `[x0, y0, x1, y1]` : un segment par côté droit,
/// `STEPS` par côté courbe (une poignée non nulle à l'un de ses bouts).
pub fn flatten(points: &[PathPoint]) -> Vec<[f32; 4]> {
    let n = points.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let p0 = (a.x, a.y);
        let p1 = (a.x + a.handle_out.x, a.y + a.handle_out.y);
        let p2 = (b.x + b.handle_in.x, b.y + b.handle_in.y);
        let p3 = (b.x, b.y);
        let straight = a.handle_out == Point { x: 0.0, y: 0.0 } && b.handle_in == Point { x: 0.0, y: 0.0 };
        let steps = if straight { 1 } else { STEPS };
        let at = |t: f64| {
            let u = 1.0 - t;
            let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + w3 * p3.0, w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + w3 * p3.1)
        };
        let mut last = p0;
        for s in 1..=steps {
            let next = if s == steps { p3 } else { at(s as f64 / steps as f64) };
            out.push([last.0 as f32, last.1 as f32, next.0 as f32, next.1 as f32]);
            last = next;
        }
    }
    out
}

fn number(value: Option<Value>, default: f64) -> f64 {
    value.and_then(|v| v.as_number()).unwrap_or(default)
}

fn point(value: Option<Value>, default: (f64, f64)) -> (f64, f64) {
    match value {
        Some(Value::Point(p)) => (p.x, p.y),
        _ => default,
    }
}

/// Les masques du clip à l'instant `local`, au format de `mask.wgsl` (64
/// octets chacun), et les segments de leurs tracés.
fn pack(clip: &Clip, local: Time) -> (Vec<u8>, Vec<[f32; 4]>) {
    let mut bytes = Vec::new();
    let mut segments: Vec<[f32; 4]> = Vec::new();
    for mask in &clip.masks {
        let shape = match mask.shape {
            MaskShape::Rectangle => 0u32,
            MaskShape::Ellipse => 1,
            MaskShape::Path => 2,
        };
        let mode = match mask.mode {
            MaskMode::Add => 0u32,
            MaskMode::Subtract => 1,
            MaskMode::Intersect => 2,
        };
        let first = segments.len() as u32;
        if mask.shape == MaskShape::Path {
            if let Some(Value::Path(points)) = mask.prop("path", local) {
                segments.extend(flatten(&points));
            }
        }
        let count = segments.len() as u32 - first;
        let (cx, cy) = point(mask.prop("center", local), (0.0, 0.0));
        let (sx, sy) = point(mask.prop("size", local), (400.0, 300.0));
        let words = [shape, mode, mask.inverted as u32, first, count, 0, 0, 0];
        bytes.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        let floats = [
            cx,
            cy,
            sx,
            sy,
            number(mask.prop("roundness", local), 0.0),
            number(mask.prop("feather", local), 0.0),
            number(mask.prop("expansion", local), 0.0),
            number(mask.prop("opacity", local), 1.0).clamp(0.0, 1.0),
        ];
        bytes.extend(floats.iter().flat_map(|f| (*f as f32).to_le_bytes()));
    }
    (bytes, segments)
}

fn storage(gpu: &Gpu, bytes: &[u8]) -> wgpu::Buffer {
    // Un tampon vide n'est pas permis : quelques zéros à la place.
    let zeros = [0u8; 16];
    let contents = if bytes.is_empty() { &zeros[..] } else { bytes };
    gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("masques"),
        contents,
        usage: wgpu::BufferUsages::STORAGE,
    })
}

/// L'image du calque passée par ses masques. `layer` : taille du calque en
/// pixels du calque (celle qu'il occupe, avant transformation).
pub(crate) fn apply(gpu: &Gpu, image: &Image, clip: &Clip, local: Time, layer: (f64, f64)) -> Res<Image> {
    let (masks, segments) = pack(clip, local);
    let out = Image::new(gpu, image.width, image.height)?;
    let k = (layer.0 / image.width as f64, layer.1 / image.height as f64);
    let bits = |v: f64| (v as f32).to_bits();
    let params =
        uniform(gpu, &[[bits(layer.0), bits(layer.1), bits(k.0), bits(k.1)], [clip.masks.len() as u32, 0, 0, 0]]);
    let segment_bytes: Vec<u8> = segments.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
    let (masks, segments) = (storage(gpu, &masks), storage(gpu, &segment_bytes));
    let (src, dst) = (view(&image.texture), view(&out.texture));
    gpu.mask.dispatch(
        gpu,
        &[
            wgpu::BindingResource::TextureView(&src),
            wgpu::BindingResource::TextureView(&dst),
            params.as_entire_binding(),
            masks.as_entire_binding(),
            segments.as_entire_binding(),
        ],
        (image.width, image.height),
    );
    Ok(out)
}

/// Le calque `layer` (taille de la sortie) gardé là où le cache `matte` le
/// permet. `mode` : un nom de `kino_core::MATTES` autre que `none`.
pub(crate) fn matte(gpu: &Gpu, layer: &Image, matte: &Image, mode: &str) -> Res<Image> {
    let mode = match mode {
        "alpha_inverted" => 1u32,
        "luma" => 2,
        "luma_inverted" => 3,
        _ => 0,
    };
    let out = Image::new(gpu, layer.width, layer.height)?;
    let params = uniform(gpu, &[[mode, 0, 0, 0]]);
    let (a, b, dst) = (view(&layer.texture), view(&matte.texture), view(&out.texture));
    gpu.matte.dispatch(
        gpu,
        &[
            wgpu::BindingResource::TextureView(&a),
            wgpu::BindingResource::TextureView(&b),
            wgpu::BindingResource::TextureView(&dst),
            params.as_entire_binding(),
        ],
        (layer.width, layer.height),
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_sides_are_one_segment_curves_many() {
        let square: Vec<PathPoint> =
            [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].map(|(x, y)| PathPoint::corner(x, y)).to_vec();
        let segments = flatten(&square);
        assert_eq!(segments.len(), 4);
        assert_eq!(segments[3], [0.0, 10.0, 0.0, 0.0], "le tracé se referme");

        let mut round = square.clone();
        round[0].handle_out = Point { x: 5.0, y: -5.0 };
        let segments = flatten(&round);
        assert_eq!(segments.len(), STEPS + 3);
        // Les morceaux se suivent et la courbe finit sur le sommet suivant.
        for pair in segments.windows(2) {
            assert_eq!([pair[0][2], pair[0][3]], [pair[1][0], pair[1][1]]);
        }
        assert_eq!([segments[STEPS - 1][2], segments[STEPS - 1][3]], [10.0, 0.0]);
        // La poignée tire la courbe vers le haut (y négatif).
        assert!(segments[STEPS / 2][1] < 0.0);
    }
}
