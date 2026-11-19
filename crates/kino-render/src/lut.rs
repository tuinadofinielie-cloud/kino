//! Tables de couleurs 3D (format `.cube` d'Adobe / Resolve) : lecture du
//! fichier, envoi sur la carte en texture 3D (16 bits flottants, filtrée),
//! et cache par chemin (rechargée si le fichier change).

use crate::gpu::Gpu;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Au plus 128 points par côté (2 millions de couleurs) ; les fichiers
/// courants en ont 17, 33 ou 65.
const MAX_SIZE: usize = 128;

/// Les tables chargées : chemin → (date du fichier, texture).
pub(crate) type Cache = HashMap<PathBuf, (Option<SystemTime>, Arc<wgpu::TextureView>)>;

/// Une table lue : `size`³ couleurs, le rouge variant le plus vite, puis le
/// vert, puis le bleu (l'ordre du format, celui de la texture).
#[derive(Debug, PartialEq)]
pub(crate) struct Cube {
    pub size: usize,
    pub data: Vec<[f32; 3]>,
}

/// Lit le texte d'un fichier `.cube`. Seules les tables 3D sur le domaine 0..1
/// sont prises ; l'erreur dit pourquoi un fichier est refusé.
pub(crate) fn parse(text: &str) -> Result<Cube, String> {
    let mut size = None;
    let mut data = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |msg: &str| format!("ligne {} : {msg}", n + 1);
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or_default();
        match first {
            "TITLE" => {}
            "LUT_1D_SIZE" => return Err(at("table 1D non prise en charge (seules les tables 3D le sont)")),
            "LUT_3D_SIZE" => {
                let s: usize = words.next().and_then(|w| w.parse().ok()).ok_or_else(|| at("taille illisible"))?;
                if !(2..=MAX_SIZE).contains(&s) {
                    return Err(at(&format!("taille {s} : de 2 à {MAX_SIZE} points par côté")));
                }
                size = Some(s);
            }
            "DOMAIN_MIN" | "DOMAIN_MAX" => {
                let want = if first == "DOMAIN_MIN" { 0.0 } else { 1.0 };
                let values: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
                if values.len() != 3 || values.iter().any(|v| (v - want).abs() > 1e-6) {
                    return Err(at("seul le domaine 0..1 est pris en charge"));
                }
            }
            _ if first.starts_with(|c: char| c.is_ascii_alphabetic()) => {}
            _ => {
                let values: Vec<f32> = line
                    .split_whitespace()
                    .map(|w| w.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| at("nombre illisible"))?;
                if values.len() != 3 || values.iter().any(|v| !v.is_finite()) {
                    return Err(at("il faut trois nombres (rouge, vert, bleu)"));
                }
                data.push([values[0], values[1], values[2]]);
            }
        }
    }
    let size = size.ok_or("pas de ligne `LUT_3D_SIZE` : ce n'est pas une table 3D")?;
    if data.len() != size * size * size {
        return Err(format!("{} couleurs au lieu de {} ({size}³)", data.len(), size * size * size));
    }
    Ok(Cube { size, data })
}

/// La table du fichier `path`, sur la carte ; lue une fois, relue si le
/// fichier a changé depuis.
pub(crate) fn load(gpu: &Gpu, path: &Path) -> Result<Arc<wgpu::TextureView>, String> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut cache = gpu.luts.lock().map_err(|_| "cache des tables inutilisable".to_string())?;
    if let Some((date, view)) = cache.get(path) {
        if *date == modified {
            return Ok(Arc::clone(view));
        }
    }
    let shown = path.display();
    let text = std::fs::read_to_string(path).map_err(|e| format!("table {shown} illisible : {e}"))?;
    let cube = parse(&text).map_err(|e| format!("table {shown} : {e}"))?;
    let view = Arc::new(texture(&gpu.device, &gpu.queue, cube.size as u32, &cube.data));
    cache.insert(path.to_path_buf(), (modified, Arc::clone(&view)));
    Ok(view)
}

/// Une texture 3D `size`³ (rgba16float, alpha à 1) remplie de `data`.
pub(crate) fn texture(device: &wgpu::Device, queue: &wgpu::Queue, size: u32, data: &[[f32; 3]]) -> wgpu::TextureView {
    let extent = wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("table de couleurs"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes: Vec<u8> =
        data.iter().flat_map(|c| [c[0], c[1], c[2], 1.0]).flat_map(|v| half(v).to_le_bytes()).collect();
    queue.write_texture(
        texture.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 8), rows_per_image: Some(size) },
        extent,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// `f32` → 16 bits flottants (arrondi au plus proche, saturé à ±65 504).
fn half(x: f32) -> u16 {
    let sign = ((x.to_bits() >> 16) & 0x8000) as u16;
    let a = x.abs();
    if a.is_nan() {
        return 0x7e00;
    }
    if a >= 65504.0 {
        return sign | 0x7bff;
    }
    if a < 6.103_515_6e-5 {
        // Nombres sous-normaux : multiples de 2⁻²⁴.
        return sign | (a / 5.960_464_5e-8).round() as u16;
    }
    let bits = a.to_bits();
    let exp = ((bits >> 23) as i32 - 127 + 15) as u32;
    let mantissa = bits & 0x7f_ffff;
    let mut h = (exp << 10) | (mantissa >> 13);
    if mantissa & 0x1000 != 0 {
        h += 1;
    }
    sign | h as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_cube_file() {
        let text = "# commentaire\nTITLE \"inverse\"\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n\n\
                    1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n";
        let cube = parse(text).unwrap();
        assert_eq!(cube.size, 2);
        assert_eq!(cube.data[1], [0.0, 1.0, 1.0], "le rouge varie le plus vite");
        assert_eq!(cube.data[7], [0.0, 0.0, 0.0]);
    }

    #[test]
    fn refuses_what_it_cannot_use() {
        let err = |t: &str| parse(t).unwrap_err();
        assert!(err("LUT_1D_SIZE 4\n0 0 0\n").contains("1D"));
        assert!(err("LUT_3D_SIZE 2\n0 0 0\n").contains("1 couleurs au lieu de 8"));
        assert!(err("0 0 0\n").contains("LUT_3D_SIZE"));
        assert!(err("LUT_3D_SIZE 2\nDOMAIN_MAX 2 2 2\n").contains("domaine"));
        assert!(err("LUT_3D_SIZE 2\n0 0 x\n").contains("ligne 2"));
        assert!(err("LUT_3D_SIZE 1\n").contains("de 2 à"));
    }

    #[test]
    fn half_floats() {
        assert_eq!(half(0.0), 0);
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(-2.0), 0xc000);
        assert_eq!(half(0.5), 0x3800);
        assert_eq!(half(1e9), 0x7bff);
        assert_eq!(half(65504.0), 0x7bff);
        // 1/3 ≈ 0x3555 en demi-précision.
        assert_eq!(half(1.0 / 3.0), 0x3555);
    }
}
