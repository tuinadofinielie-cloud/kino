//! Oscilloscopes de l'étalonnage : forme d'onde (luma par colonne) et
//! vecteurscope (chrominance), calculés sur la carte à partir de l'image
//! affichée par la visionneuse. Les repères (graduations, cibles des couleurs) sont dessinés par
//! l'interface par-dessus.

use crate::gpu::{view, Gpu, Res};
use crate::image::{DisplayImage, Image};
use kino_media::Frame;
use wgpu::util::DeviceExt;

/// Côté de chaque oscilloscope, en cases (et en pixels de l'image rendue).
pub const SCOPE_SIZE: u32 = 256;

/// L'image des deux oscilloscopes côte à côte (512 × 256) : à gauche la forme
/// d'onde (de bas en haut : luma Y' de 0 à 100 %, de gauche à droite : les
/// colonnes de l'image), à droite le vecteurscope (Cb vers la droite, Cr vers
/// le haut, à l'échelle 0,9 ; le centre est le gris), en pixels sRGB.
pub fn scopes(gpu: &Gpu, image: &DisplayImage) -> Res<Frame> {
    let cells = (SCOPE_SIZE * SCOPE_SIZE) as u64;
    let counts = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("oscilloscopes"),
        size: cells * 2 * 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let src = image.view();
    gpu.scope_count.dispatch(
        gpu,
        &[wgpu::BindingResource::TextureView(&src), counts.as_entire_binding()],
        (image.width, image.height),
    );
    let pixels = image.width as f32 * image.height as f32;
    let even_waveform = image.height as f32 / SCOPE_SIZE as f32 * (image.width as f32 / SCOPE_SIZE as f32).max(1.0);
    let even_vector = pixels / cells as f32;
    let words: Vec<u8> = [even_waveform, even_vector, 0.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
    let params = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &words,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let out = Image::new(gpu, SCOPE_SIZE * 2, SCOPE_SIZE)?;
    let dst = view(&out.texture);
    gpu.scope_draw.dispatch(
        gpu,
        &[counts.as_entire_binding(), wgpu::BindingResource::TextureView(&dst), params.as_entire_binding()],
        (out.width, out.height),
    );
    out.download(gpu)
}
