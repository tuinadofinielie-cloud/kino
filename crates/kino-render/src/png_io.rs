//! Lire et écrire des PNG (sorties de `render_frame`, images de référence des tests).

use crate::gpu::{RenderError, Res};
use kino_media::Frame;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

/// Écrit une image RGBA 8 bits (sRGB, alpha droit).
pub fn write_png(path: &Path, frame: &Frame) -> Res<()> {
    let fail = |e: &dyn std::fmt::Display| RenderError(format!("écriture de {} impossible : {e}", path.display()));
    let file = File::create(path).map_err(|e| fail(&e))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| fail(&e))?;
    writer.write_image_data(&frame.pixels).map_err(|e| fail(&e))?;
    writer.finish().map_err(|e| fail(&e))
}

/// Lit un PNG RGBA 8 bits, celui qu'écrit `write_png`.
pub fn read_png(path: &Path) -> Res<Frame> {
    let fail = |e: &dyn std::fmt::Display| RenderError(format!("lecture de {} impossible : {e}", path.display()));
    let file = File::open(path).map_err(|e| fail(&e))?;
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().map_err(|e| fail(&e))?;
    let mut pixels = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut pixels).map_err(|e| fail(&e))?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(fail(&format!("format {:?} {:?}, RGBA 8 bits attendu", info.color_type, info.bit_depth)));
    }
    pixels.truncate(info.buffer_size());
    Ok(Frame { width: info.width, height: info.height, pixels })
}
