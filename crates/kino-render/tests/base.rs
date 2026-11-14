//! Socle du rendu : aller-retour d'une image par la carte, lumière linéaire, PNG.

use kino_media::Frame;
use kino_render::{read_png, write_png, Gpu, Image};
use std::sync::OnceLock;

/// Une seule ouverture de la carte pour tous les tests du fichier.
fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système");
        eprintln!("carte : {}", gpu.adapter());
        gpu
    })
}

fn frame(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| pixel(x, y)).collect();
    Frame { width, height, pixels }
}

fn assert_close(got: &Frame, want: &Frame, tolerance: u8) {
    assert_eq!((got.width, got.height), (want.width, want.height));
    for (i, (g, w)) in got.pixels.chunks(4).zip(want.pixels.chunks(4)).enumerate() {
        let off = g.iter().zip(w).any(|(a, b)| a.abs_diff(*b) > tolerance);
        assert!(!off, "pixel {} ({}, {}) : lu {g:?}, attendu {w:?}", i, i as u32 % want.width, i as u32 / want.width);
    }
}

#[test]
fn opaque_colors_come_back_unchanged() {
    // Toutes les valeurs de 0 à 255 sur chaque composante.
    let src = frame(256, 3, |x, y| {
        let v = x as u8;
        match y {
            0 => [v, 255 - v, v.wrapping_mul(7), 255],
            1 => [v.wrapping_mul(13), v, 255 - v, 255],
            _ => [v, v, v, 255],
        }
    });
    let back = Image::upload(gpu(), &src).unwrap().download(gpu()).unwrap();
    assert_close(&back, &src, 0);
}

#[test]
fn transparency_survives_premultiplication() {
    let src = frame(255, 2, |x, y| {
        let a = x as u8 + 1;
        if y == 0 {
            [200, 100, 50, a]
        } else {
            [17, 240, 128, a]
        }
    });
    let back = Image::upload(gpu(), &src).unwrap().download(gpu()).unwrap();
    assert_close(&back, &src, 1);
    // Entièrement transparent : la couleur n'a plus de sens, elle revient noire.
    let clear = frame(4, 4, |_, _| [90, 90, 90, 0]);
    let back = Image::upload(gpu(), &clear).unwrap().download(gpu()).unwrap();
    assert!(back.pixels.iter().all(|&v| v == 0), "{:?}", &back.pixels[..8]);
}

#[test]
fn work_values_are_linear_and_premultiplied() {
    // sRGB 188 ≈ 0,5029 en lumière linéaire : la moitié de la lumière du blanc.
    let src = frame(2, 1, |x, _| if x == 0 { [188, 0, 255, 255] } else { [188, 188, 188, 128] });
    let values = Image::upload(gpu(), &src).unwrap().read_linear(gpu()).unwrap();
    let close = |a: f32, b: f32| (a - b).abs() < 0.002;
    let [r, g, b, a] = values[0];
    assert!(close(r, 0.5029) && g == 0.0 && close(b, 1.0) && close(a, 1.0), "{:?}", values[0]);
    let alpha = 128.0 / 255.0;
    let [r, _, _, a] = values[1];
    assert!(close(a, alpha) && close(r, 0.5029 * alpha), "{:?}", values[1]);
}

#[test]
fn odd_sizes_and_new_images() {
    // Une largeur dont les lignes ne tombent pas sur 256 octets.
    let src = frame(37, 5, |x, y| [x as u8 * 6, y as u8 * 50, 77, 255]);
    let back = Image::upload(gpu(), &src).unwrap().download(gpu()).unwrap();
    assert_close(&back, &src, 0);
    let empty = Image::new(gpu(), 3, 2).unwrap().download(gpu()).unwrap();
    assert!(empty.pixels.iter().all(|&v| v == 0));
    assert!(Image::new(gpu(), 0, 10).is_err());
    assert!(Image::new(gpu(), 1 << 20, 1).is_err());
    let bad = Frame { width: 4, height: 4, pixels: vec![0; 10] };
    assert!(Image::upload(gpu(), &bad).is_err());
}

#[test]
fn png_roundtrip() {
    let src = frame(19, 7, |x, y| [x as u8 * 13, y as u8 * 30, 200, (x * 10) as u8 + 5]);
    let path = std::env::temp_dir().join(format!("kino-render-{}.png", std::process::id()));
    write_png(&path, &src).unwrap();
    let back = read_png(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(back, src);
    assert!(read_png(std::path::Path::new("introuvable.png")).is_err());
}

#[test]
fn display_image_is_opaque_over_black() {
    // Rouge à moitié transparent, blanc opaque, rien.
    let src = frame(3, 1, |x, _| [[255, 0, 0, 128], [255, 255, 255, 255], [90, 90, 90, 0]][x as usize]);
    let display = Image::upload(gpu(), &src).unwrap().to_display(gpu());
    let back = display.download(gpu()).unwrap();
    // Moitié de rouge en lumière linéaire sur du noir : 0,5 → 188 en sRGB.
    let red = &back.pixels[0..4];
    assert!((red[0] as i32 - 188).abs() <= 1 && red[1] == 0 && red[2] == 0 && red[3] == 255, "{red:?}");
    assert_eq!(&back.pixels[4..8], &[255, 255, 255, 255]);
    assert_eq!(&back.pixels[8..12], &[0, 0, 0, 255]);
    // Le format qu'egui attend de ses textures.
    assert_eq!(display.view().texture().format(), kino_render::wgpu::TextureFormat::Rgba8Unorm);
}
