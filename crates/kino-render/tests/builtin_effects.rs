//! Les effets intégrés : chacun vérifié par le calcul sur une mire, et
//! comparé à son image de référence (`tests/reference/<effet>.png`).
//! `KINO_UPDATE_REFERENCES=1 cargo test -p kino-render` les régénère : à
//! faire seulement après avoir regardé les nouvelles images.

use kino_core::*;
use kino_media::Frame;
use kino_render::{read_png, render_sequence, write_png, EffectRegistry, FrameSource, Gpu};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

const W: u32 = 128;
const H: u32 = 64;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn registry() -> &'static EffectRegistry {
    static REGISTRY: OnceLock<EffectRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let (registry, problems) = EffectRegistry::builtin();
        assert!(problems.is_empty(), "{problems:?}");
        registry
    })
}

/// Mire 128×64 : en haut le tour des teintes, puis une rampe de gris (sRGB),
/// un gris uni et un damier noir et blanc de 4 px.
fn card() -> Frame {
    let hue = |x: u32| {
        let h = x as f64 / W as f64 * 6.0;
        let f = |n: f64| {
            let k = (n + h) % 6.0;
            (1.0 - (k.min(4.0 - k).clamp(0.0, 1.0))) * 255.0
        };
        [f(5.0).round() as u8, f(3.0).round() as u8, f(1.0).round() as u8, 255]
    };
    let pixels = (0..H)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .flat_map(|(x, y)| match y {
            0..32 => hue(x),
            32..44 => {
                let v = (x * 2) as u8;
                [v, v, v, 255]
            }
            44..52 => [128, 128, 128, 255],
            _ => {
                let v = if (x / 4 + y / 4) % 2 == 0 { 0 } else { 255 };
                [v, v, v, 255]
            }
        })
        .collect();
    Frame { width: W, height: H, pixels }
}

struct Card(Frame);

impl FrameSource for Card {
    fn frame(&mut self, _: &Media, _: Time, _: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        Ok(Arc::new(self.0.clone()))
    }
}

/// La mire passée par l'effet `kind` : valeurs linéaires et image sRGB.
fn apply(source: &Frame, kind: Option<&str>, params: &[(&str, f64)]) -> (Vec<[f32; 4]>, Frame) {
    let params: Vec<_> = params.iter().map(|(k, v)| (*k, Value::Number(*v))).collect();
    apply_values(source, kind, &params)
}

/// Comme `apply`, avec des valeurs de tout type.
fn apply_values(source: &Frame, kind: Option<&str>, params: &[(&str, Value)]) -> (Vec<[f32; 4]>, Frame) {
    let (values, image, warnings) = apply_warned(source, kind, params);
    assert!(warnings.is_empty(), "{warnings:?}");
    (values, image)
}

/// Comme `apply_values`, en rendant aussi les avertissements du rendu.
fn apply_warned(source: &Frame, kind: Option<&str>, params: &[(&str, Value)]) -> (Vec<[f32; 4]>, Frame, Vec<String>) {
    let mut ed = Editor::new(Project::new("effets"));
    let main = ed.project().main().id;
    let (w, h) = (source.width, source.height);
    ed.apply(Command::SetSequence { sequence_id: main, name: None, width: Some(w), height: Some(h), fps: None })
        .unwrap();
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "mire.png".into(),
            kind: MediaKind::Image,
            duration: None,
            width: Some(w),
            height: Some(h),
            fps: None,
            has_audio: Some(false),
        })
        .unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    if let Some(kind) = kind {
        let params = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        ed.apply(Command::AddEffect { clip_id: clip, kind: kind.into(), params }).unwrap();
    }
    let out =
        render_sequence(gpu(), ed.project(), registry(), main, Time::ZERO, 1.0, &mut Card(source.clone())).unwrap();
    (out.image.read_linear(gpu()).unwrap(), out.image.download(gpu()).unwrap(), out.warnings)
}

fn original() -> Vec<[f32; 4]> {
    apply(&card(), None, &[]).0
}

fn at(values: &[[f32; 4]], x: u32, y: u32) -> [f32; 4] {
    values[(y * W + x) as usize]
}

/// Chaque pixel de `got` vaut `f(pixel d'origine)` (tolérance des 16 bits flottants).
fn assert_map(got: &[[f32; 4]], f: impl Fn([f32; 4]) -> [f32; 4]) {
    for (i, (g, o)) in got.iter().zip(original()).enumerate() {
        let want = f(o);
        let ok = g.iter().zip(want).all(|(a, b)| (a - b).abs() <= 0.002 + 0.002 * b.abs());
        assert!(ok, "pixel ({}, {}) : {g:?} au lieu de {want:?} (origine {o:?})", i as u32 % W, i as u32 / W);
    }
}

fn luma(c: [f32; 4]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Compare à l'image de référence, ou la (ré)écrit si on le demande.
fn reference(name: &str, image: &Frame) {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "reference", &format!("{name}.png")].iter().collect();
    if std::env::var_os("KINO_UPDATE_REFERENCES").is_some_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, image).unwrap();
        return;
    }
    let want = read_png(&path).unwrap_or_else(|e| {
        panic!("{e} : lancer une fois avec KINO_UPDATE_REFERENCES=1, puis regarder l'image avant de la garder")
    });
    assert_eq!((image.width, image.height), (want.width, want.height));
    let worst = image.pixels.iter().zip(&want.pixels).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 2, "{name} : écart de {worst} niveaux avec {}", path.display());
}

#[test]
fn the_card_itself() {
    let (_, image) = apply(&card(), None, &[]);
    assert_eq!(image, card());
    reference("mire", &image);
}

#[test]
fn exposure() {
    let (values, _) = apply(&card(), Some("exposure"), &[("stops", 1.0)]);
    assert_map(&values, |c| [c[0] * 2.0, c[1] * 2.0, c[2] * 2.0, c[3]]);
    let (values, image) = apply(&card(), Some("exposure"), &[("stops", -1.0)]);
    assert_map(&values, |c| [c[0] * 0.5, c[1] * 0.5, c[2] * 0.5, c[3]]);
    reference("exposure", &image);
}

#[test]
fn brightness_contrast() {
    let (values, _) = apply(&card(), Some("brightness_contrast"), &[("brightness", 0.1)]);
    assert_map(&values, |c| [c[0] + 0.1, c[1] + 0.1, c[2] + 0.1, c[3]]);
    let (values, image) = apply(&card(), Some("brightness_contrast"), &[("contrast", 0.5)]);
    let f = |v: f32| ((v - 0.18) * 1.5 + 0.18).max(0.0);
    assert_map(&values, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]]);
    reference("brightness_contrast", &image);
}

#[test]
fn saturation() {
    let (values, _) = apply(&card(), Some("saturation"), &[("amount", 0.0)]);
    assert_map(&values, |c| [luma(c), luma(c), luma(c), c[3]]);
    let (values, image) = apply(&card(), Some("saturation"), &[("amount", 1.5)]);
    let f = |c: [f32; 4], v: f32| (luma(c) + (v - luma(c)) * 1.5).max(0.0);
    assert_map(&values, |c| [f(c, c[0]), f(c, c[1]), f(c, c[2]), c[3]]);
    reference("saturation", &image);
}

#[test]
fn black_and_white() {
    let (values, image) = apply(&card(), Some("black_and_white"), &[]);
    assert_map(&values, |c| [luma(c), luma(c), luma(c), c[3]]);
    reference("black_and_white", &image);
    let (values, _) = apply(&card(), Some("black_and_white"), &[("amount", 0.0)]);
    assert_map(&values, |c| c);
}

#[test]
fn hue_shift() {
    let (values, image) = apply(&card(), Some("hue_shift"), &[("angle", 120.0)]);
    // Le rouge pur (coin haut gauche) devient vert pur ; les gris ne bougent pas.
    let red = at(&values, 0, 0);
    assert!(red[0].abs() < 0.003 && (red[1] - 1.0).abs() < 0.003 && red[2].abs() < 0.003, "{red:?}");
    let gray = original()[(48 * W) as usize];
    let got = at(&values, 0, 48);
    assert!(got.iter().zip(gray).all(|(a, b)| (a - b).abs() < 0.002), "{got:?} / {gray:?}");
    reference("hue_shift", &image);
    let (values, _) = apply(&card(), Some("hue_shift"), &[("angle", 0.0)]);
    assert_map(&values, |c| c);
}

#[test]
fn vignette() {
    let (values, image) = apply(&card(), Some("vignette"), &[("amount", 0.5), ("size", 0.2), ("softness", 0.3)]);
    let o = original();
    // Au centre, rien ; dans les coins (au-delà de 0,5 du centre), la moitié de la lumière.
    let center = at(&values, W / 2, H / 2);
    assert!((center[0] - o[(H / 2 * W + W / 2) as usize][0]).abs() < 0.002);
    for (x, y) in [(0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1)] {
        let (got, was) = (at(&values, x, y), o[(y * W + x) as usize]);
        assert!(got.iter().zip(was).take(3).all(|(g, w)| (g - w * 0.5).abs() < 0.003), "({x}, {y}) : {got:?}");
    }
    reference("vignette", &image);
}

#[test]
fn sharpen() {
    let (values, image) = apply(&card(), Some("sharpen"), &[("amount", 1.0), ("radius", 1.0)]);
    // Sur le gris uni, rien ne change ; sur le damier, le contraste dépasse l'original.
    let o = original();
    for x in 2..W - 2 {
        let (got, was) = (at(&values, x, 48), o[(48 * W + x) as usize]);
        assert!((got[0] - was[0]).abs() < 0.002, "({x}, 48) : {got:?}");
    }
    let row: Vec<f32> = (0..W).map(|x| at(&values, x, 58)[0]).collect();
    assert!(row.iter().cloned().fold(0.0, f32::max) > 1.2, "{row:?}");
    assert!(row.iter().all(|v| *v >= 0.0));
    reference("sharpen", &image);
}

#[test]
fn invert() {
    let (_, image) = apply(&card(), Some("invert"), &[]);
    // En sRGB : chaque niveau devient son complément.
    for (got, was) in image.pixels.chunks(4).zip(card().pixels.chunks(4)) {
        for i in 0..3 {
            assert!(got[i].abs_diff(255 - was[i]) <= 1, "{got:?} / {was:?}");
        }
    }
    reference("invert", &image);
    let (values, _) = apply(&card(), Some("invert"), &[("amount", 0.0)]);
    assert_map(&values, |c| c);
}

#[test]
fn crop() {
    let params = [("left", 0.25), ("right", 0.125), ("top", 0.5), ("bottom", 0.0)];
    let (values, image) = apply(&card(), Some("crop"), &params);
    let o = original();
    for y in 0..H {
        for x in 0..W {
            let kept = (32..112).contains(&x) && y >= 32;
            let want = if kept { o[(y * W + x) as usize] } else { [0.0; 4] };
            assert_eq!(at(&values, x, y), want, "({x}, {y})");
        }
    }
    reference("crop", &image);
}

#[test]
fn gaussian_blur() {
    // Un point blanc sur du noir : il s'étale selon une gaussienne d'écart type
    // rayon / 3, en deux passages, et sa lumière totale est conservée.
    let size = 33;
    let pixels = (0..size * size).flat_map(|i| if i == size * size / 2 { [255; 4] } else { [0, 0, 0, 255] }).collect();
    let dot = Frame { width: size, height: size, pixels };
    let (values, _) = apply(&dot, Some("gaussian_blur"), &[("radius", 6.0)]);
    let sigma = 2.0_f64;
    let weights: Vec<f64> = (-6..=6).map(|i: i32| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp()).collect();
    let total: f64 = weights.iter().sum();
    let g = |d: i32| if d.abs() <= 6 { weights[(d + 6) as usize] / total } else { 0.0 };
    let c = (size / 2) as i32;
    let mut sum = 0.0;
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let got = values[(y * size as i32 + x) as usize];
            let want = g(x - c) * g(y - c);
            assert!((got[0] as f64 - want).abs() < 0.0005 + want * 0.003, "({x}, {y}) : {} au lieu de {want}", got[0]);
            assert_eq!(got[3], 1.0);
            sum += got[0] as f64;
        }
    }
    assert!((sum - 1.0).abs() < 0.01, "{sum}");
    // Rayon nul : l'image est intacte.
    let (values, _) = apply(&card(), Some("gaussian_blur"), &[("radius", 0.0)]);
    assert_map(&values, |c| c);
    reference("gaussian_blur", &apply(&card(), Some("gaussian_blur"), &[("radius", 3.0)]).1);
}

/// Pixel d'origine, coordonnées ramenées dans l'image (bords prolongés).
fn orig(o: &[[f32; 4]], x: i32, y: i32) -> [f32; 4] {
    o[(y.clamp(0, H as i32 - 1) as u32 * W + x.clamp(0, W as i32 - 1) as u32) as usize]
}

fn assert_close_all(got: &[[f32; 4]], want: impl Fn(u32, u32) -> [f32; 4]) {
    for y in 0..H {
        for x in 0..W {
            let (g, w) = (at(got, x, y), want(x, y));
            let ok = g.iter().zip(w).all(|(a, b)| (a - b).abs() <= 0.003 + 0.003 * b.abs());
            assert!(ok, "({x}, {y}) : {g:?} au lieu de {w:?}");
        }
    }
}

#[test]
fn directional_blur() {
    // Longueur 8 : moyenne de 9 pixels, de -4 à +4, le long de la direction.
    let o = original();
    let mean = |x: u32, y: u32, dx: i32, dy: i32| {
        let mut sum = [0.0; 4];
        for i in -4..=4 {
            let c = orig(&o, x as i32 + i * dx, y as i32 + i * dy);
            (0..4).for_each(|k| sum[k] += c[k] / 9.0);
        }
        sum
    };
    let (values, image) = apply(&card(), Some("directional_blur"), &[("length", 8.0), ("angle", 0.0)]);
    assert_close_all(&values, |x, y| mean(x, y, 1, 0));
    reference("directional_blur", &image);
    let (values, _) = apply(&card(), Some("directional_blur"), &[("length", 8.0), ("angle", 90.0)]);
    assert_close_all(&values, |x, y| mean(x, y, 0, 1));
    let (values, _) = apply(&card(), Some("directional_blur"), &[("length", 0.0)]);
    assert_map(&values, |c| c);
}

#[test]
fn curves() {
    // Points par défaut : la diagonale, rien ne change.
    let (values, _) = apply(&card(), Some("curves"), &[]);
    assert_map(&values, |c| c);
    // Points alignés à l'envers : le négatif, comme l'effet d'inversion.
    let reversed = [("black", 1.0), ("shadows", 0.75), ("midtones", 0.5), ("highlights", 0.25), ("white", 0.0)];
    let (_, image) = apply(&card(), Some("curves"), &reversed);
    for (got, was) in image.pixels.chunks(4).zip(card().pixels.chunks(4)) {
        assert!((0..3).all(|i| got[i].abs_diff(255 - was[i]) <= 1), "{got:?} / {was:?}");
    }
    // Sur le rouge seul : vert et bleu intacts.
    let mut params: Vec<_> = reversed.iter().map(|(k, v)| (*k, Value::Number(*v))).collect();
    params.push(("channel", Value::Text("red".into())));
    let (_, image) = apply_values(&card(), Some("curves"), &params);
    for (got, was) in image.pixels.chunks(4).zip(card().pixels.chunks(4)) {
        assert!(got[0].abs_diff(255 - was[0]) <= 1 && got[1].abs_diff(was[1]) <= 1 && got[2].abs_diff(was[2]) <= 1);
    }
    // Une courbe en S, pour l'œil.
    let s_curve = [("shadows", 0.18), ("highlights", 0.82)];
    reference("curves", &apply(&card(), Some("curves"), &s_curve).1);
}

#[test]
fn chroma_key() {
    // Trois bandes : vert pur (le fond), rouge, gris.
    let pixels = (0..W * H)
        .flat_map(|i| match i % W {
            0..43 => [0, 255, 0, 255],
            43..86 => [255, 0, 0, 255],
            _ => [128, 128, 128, 255],
        })
        .collect();
    let bands = Frame { width: W, height: H, pixels };
    let (_, image) = apply(&bands, Some("chroma_key"), &[]);
    for x in 0..W {
        let got = image.pixel(x, 10);
        let want = match x {
            0..43 => [0, 0, 0, 0],
            43..86 => [255, 0, 0, 255],
            _ => [128, 128, 128, 255],
        };
        assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1), "({x}) : {got:?} au lieu de {want:?}");
    }
    // Sur la mire : le vert part, les gris restent entiers.
    let (values, image) = apply(&card(), Some("chroma_key"), &[]);
    let o = original();
    let green = (W / 3) as usize;
    assert!(values[green][3] < 0.01, "{:?}", values[green]);
    for x in 0..W {
        let (got, was) = (at(&values, x, 48), o[(48 * W + x) as usize]);
        assert!(got.iter().zip(was).all(|(g, w)| (g - w).abs() < 0.002), "({x}, 48) : {got:?} / {was:?}");
    }
    reference("chroma_key", &image);
}

#[test]
fn mirror() {
    let o = original();
    let (values, image) = apply(&card(), Some("mirror"), &[]);
    assert_close_all(&values, |x, y| orig(&o, if x < W / 2 { x } else { W - 1 - x } as i32, y as i32));
    reference("mirror", &image);
    let (values, _) = apply_values(&card(), Some("mirror"), &[("keep", Value::Text("bottom".into()))]);
    assert_close_all(&values, |x, y| orig(&o, x as i32, if y >= H / 2 { y } else { H - 1 - y } as i32));
}

fn srgb(v: f32) -> f32 {
    let v = v.max(0.0);
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn linear(v: f32) -> f32 {
    let v = v.max(0.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn pt(x: f64, y: f64) -> Value {
    Value::Point(Point { x, y })
}

#[test]
fn color_wheels() {
    // Réglages neutres : l'image ne change pas.
    let (values, _) = apply(&card(), Some("color_wheels"), &[]);
    assert_map(&values, |c| c);
    // Gain : les valeurs sRGB sont multipliées.
    let (values, _) = apply(&card(), Some("color_wheels"), &[("gain", 1.5)]);
    let f = |v: f32| linear(srgb(v) * 1.5);
    assert_map(&values, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]]);
    // Lift : les noirs montent, les blancs restent.
    let (values, _) = apply(&card(), Some("color_wheels"), &[("lift", 0.2)]);
    let f = |v: f32| linear(0.2 + srgb(v) * 0.8);
    assert_map(&values, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]]);
    // Gamma : les tons moyens bougent, pas les extrêmes.
    let (values, _) = apply(&card(), Some("color_wheels"), &[("gamma", 2.0)]);
    let f = |v: f32| linear(srgb(v).powf(0.5));
    assert_map(&values, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]]);
    // Teinte des hautes lumières vers le rouge (Cr) : le gris uni (y = 46) rougit, le vert baisse.
    let gray = at(&original(), 10, 46);
    let (values, image) = apply_values(&card(), Some("color_wheels"), &[("gain_color", pt(0.0, 0.5))]);
    let warm = at(&values, 10, 46);
    assert!(warm[0] > gray[0] * 1.3 && warm[1] < gray[1] * 0.95, "{warm:?} pour {gray:?}");
    // Un point hors du disque compte comme sur son bord.
    let (far, _) = apply_values(&card(), Some("color_wheels"), &[("lift_color", pt(0.0, 3.0))]);
    let (edge, _) = apply_values(&card(), Some("color_wheels"), &[("lift_color", pt(0.0, 1.0))]);
    assert_eq!(far, edge);
    reference("color_wheels", &image);
}

/// Écrit une table `.cube` de `size`³ couleurs, `f` donnant la couleur de
/// chaque point (r, g, b de 0 à 1), dans un dossier temporaire du test.
fn cube_file(name: &str, size: usize, f: impl Fn(f32, f32, f32) -> [f32; 3]) -> String {
    let dir = std::env::temp_dir().join(format!("kino-lut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = format!("TITLE \"{name}\"\nLUT_3D_SIZE {size}\n");
    let k = |i: usize| i as f32 / (size - 1) as f32;
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                let c = f(k(r), k(g), k(b));
                text.push_str(&format!("{} {} {}\n", c[0], c[1], c[2]));
            }
        }
    }
    let path = dir.join(format!("{name}.cube"));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn lut() {
    let text = |s: &str| Value::Text(s.into());
    // Sans fichier : rien ne change.
    let (values, _) = apply_values(&card(), Some("lut"), &[]);
    assert_map(&values, |c| c);
    // Table identité (17 points) : rien ne change, à l'interpolation près.
    let identity = cube_file("identite", 17, |r, g, b| [r, g, b]);
    let (values, _) = apply_values(&card(), Some("lut"), &[("file", text(&identity))]);
    assert_map(&values, |c| c);
    // Table inverse (2 points, linéaire en sRGB : exacte par interpolation).
    let inverse = cube_file("inverse", 2, |r, g, b| [1.0 - r, 1.0 - g, 1.0 - b]);
    let (values, image) = apply_values(&card(), Some("lut"), &[("file", text(&inverse))]);
    let f = |v: f32| linear(1.0 - srgb(v).min(1.0));
    assert_map(&values, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]]);
    reference("lut", &image);
    // À moitié : le mélange des deux.
    let (values, _) = apply_values(&card(), Some("lut"), &[("file", text(&inverse)), ("amount", Value::Number(0.5))]);
    let half = |v: f32| (v + f(v)) / 2.0;
    assert_map(&values, |c| [half(c[0]), half(c[1]), half(c[2]), c[3]]);
    // Fichier absent : signalé, et l'image passe telle quelle.
    let (values, _, warnings) = apply_warned(&card(), Some("lut"), &[("file", text("C:/nulle-part/absent.cube"))]);
    assert_map(&values, |c| c);
    assert!(warnings.iter().any(|w| w.contains("absent.cube") && w.contains("illisible")), "{warnings:?}");
}
