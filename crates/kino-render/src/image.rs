//! Images sur la carte graphique.

use crate::gpu::{Gpu, RenderError, Res};
use kino_media::Frame;

/// Format de travail : 16 bits flottants par composante, en lumière linéaire,
/// alpha prémultiplié. Les mélanges et les flous y sont justes, et les
/// valeurs au-delà de 1 (lumières fortes) ne sont pas écrêtées en route.
pub const WORK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Une image de travail, sur la carte.
pub struct Image {
    pub(crate) texture: wgpu::Texture,
    pub width: u32,
    pub height: u32,
}

impl Image {
    /// Image transparente.
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Res<Image> {
        check_size(gpu, width, height)?;
        let usage = wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        Ok(Image { texture: texture(gpu, width, height, WORK_FORMAT, usage), width, height })
    }

    /// Envoie une image décodée (sRGB, alpha droit) sur la carte.
    pub fn upload(gpu: &Gpu, frame: &Frame) -> Res<Image> {
        if frame.pixels.len() != frame.width as usize * frame.height as usize * 4 {
            return Err(RenderError(format!(
                "image {}×{} de {} octets : il en faut 4 par pixel",
                frame.width,
                frame.height,
                frame.pixels.len()
            )));
        }
        let image = Image::new(gpu, frame.width, frame.height)?;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let src = texture(gpu, frame.width, frame.height, wgpu::TextureFormat::Rgba8UnormSrgb, usage);
        gpu.queue.write_texture(
            src.as_image_copy(),
            &frame.pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(frame.width * 4), rows_per_image: None },
            src.size(),
        );
        gpu.upload.run(gpu, &src, &image.texture);
        Ok(image)
    }

    /// Ramène l'image en sRGB 8 bits, alpha droit (pour l'écran ou un fichier).
    pub fn download(&self, gpu: &Gpu) -> Res<Frame> {
        let usage = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let dst = texture(gpu, self.width, self.height, wgpu::TextureFormat::Rgba8Unorm, usage);
        gpu.download.run(gpu, &self.texture, &dst);
        let pixels = read_texture(gpu, &dst, 4)?;
        Ok(Frame { width: self.width, height: self.height, pixels })
    }

    /// L'image pour l'écran : sur fond noir, opaque, en sRGB 8 bits, sans
    /// quitter la carte (voir [`DisplayImage`]).
    pub fn to_display(&self, gpu: &Gpu) -> DisplayImage {
        let usage =
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("affichage"),
            size: wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        });
        gpu.display.run(gpu, &self.texture, &texture);
        DisplayImage { texture, width: self.width, height: self.height }
    }

    /// Les valeurs de travail telles quelles (linéaires, prémultipliées), ligne
    /// par ligne : pour les tests et les mesures.
    pub fn read_linear(&self, gpu: &Gpu) -> Res<Vec<[f32; 4]>> {
        let bytes = read_texture(gpu, &self.texture, 8)?;
        let half = |i: usize| f16_to_f32(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
        Ok((0..bytes.len() / 8).map(|p| [half(p * 8), half(p * 8 + 2), half(p * 8 + 4), half(p * 8 + 6)]).collect())
    }
}

/// Une image prête à afficher : texture `Rgba8Unorm` dont les octets sont en
/// sRGB, opaque. C'est le format qu'egui attend de ses textures : il
/// l'affiche telle quelle ([`DisplayImage::view`]), sans copie.
pub struct DisplayImage {
    pub texture: wgpu::Texture,
    pub width: u32,
    pub height: u32,
}

impl DisplayImage {
    /// Vue en lecture seule, à échantillonner.
    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            ..Default::default()
        })
    }

    /// Les pixels en mémoire (sRGB, opaques) : pour un affichage sans carte
    /// partagée, et pour les tests.
    pub fn download(&self, gpu: &Gpu) -> Res<Frame> {
        let pixels = read_texture(gpu, &self.texture, 4)?;
        Ok(Frame { width: self.width, height: self.height, pixels })
    }
}

fn check_size(gpu: &Gpu, width: u32, height: u32) -> Res<()> {
    let max = gpu.device.limits().max_texture_dimension_2d;
    if width == 0 || height == 0 || width > max || height > max {
        return Err(RenderError(format!("taille d'image {width}×{height} impossible (de 1 à {max} de côté)")));
    }
    Ok(())
}

fn texture(
    gpu: &Gpu,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

/// Copie une texture dans la mémoire du programme, sans la marge que la
/// carte impose au bout de chaque ligne (multiple de 256 octets).
fn read_texture(gpu: &Gpu, texture: &wgpu::Texture, bytes_per_pixel: u32) -> Res<Vec<u8>> {
    let (width, height) = (texture.width(), texture.height());
    let row = width * bytes_per_pixel;
    let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: None },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.wait()?;
    rx.recv()
        .map_err(|_| RenderError("lecture de l'image abandonnée par la carte".into()))?
        .map_err(|e| RenderError(format!("lecture de l'image impossible : {e}")))?;
    let mapped =
        buffer.slice(..).get_mapped_range().map_err(|e| RenderError(format!("lecture de l'image impossible : {e}")))?;
    let mut out = Vec::with_capacity((row * height) as usize);
    for y in 0..height as usize {
        let start = y * padded as usize;
        out.extend_from_slice(&mapped[start..start + row as usize]);
    }
    Ok(out)
}

/// Demi-flottant IEEE 754 (le format des textures 16 bits) vers `f32`.
fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let frac = (h & 0x3ff) as f32;
    sign * match exp {
        0 => frac * 2f32.powi(-24),
        31 if frac == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

#[cfg(test)]
mod tests {
    use super::f16_to_f32;

    #[test]
    fn half_floats() {
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xc000), -2.0);
        assert_eq!(f16_to_f32(0x3800), 0.5);
        assert_eq!(f16_to_f32(0x0001), 2f32.powi(-24));
        assert_eq!(f16_to_f32(0x7c00), f32::INFINITY);
        assert!(f16_to_f32(0x7e00).is_nan());
    }
}
