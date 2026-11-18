//! Le générateur de texte : centré sur sa position, net à toutes les échelles,
//! contour, alignement, espacement, machine à écrire (`reveal`), police
//! absente signalée ; et une image de référence (`tests/reference/texte.png`,
//! régénérée par `KINO_UPDATE_REFERENCES=1` après l'avoir regardée).
//! La police vient du test (Hack) : le résultat ne dépend pas de la machine.

use kino_core::*;
use kino_media::Frame;
use kino_render::{read_png, render_sequence, write_png, EffectRegistry, FrameSource, Gpu, Rendered};
use std::path::PathBuf;
use std::sync::{Arc, Once, OnceLock};

const W: u32 = 320;
const H: u32 = 160;
const BG: [u8; 4] = [32, 32, 32, 255];

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn registry() -> &'static EffectRegistry {
    static REGISTRY: OnceLock<EffectRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| EffectRegistry::builtin().0)
}

fn font() {
    static FONT: Once = Once::new();
    FONT.call_once(|| kino_render::text::add_font(epaint_default_fonts::HACK_REGULAR.to_vec()));
}

struct NoMedia;

impl FrameSource for NoMedia {
    fn frame(&mut self, media: &Media, _: Time, _: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        Err(format!("{} : pas de média dans ces tests", media.path))
    }
}

/// Un fond gris uni et un titre par-dessus, en Hack 40 px blanc.
struct Title {
    ed: Editor,
    clip: Id,
}

fn title(text: &str) -> Title {
    font();
    let mut ed = Editor::new(Project::new("texte"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: main, name: None, width: Some(W), height: Some(H), fps: None })
        .unwrap();
    let back = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let front = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let clip = |ed: &mut Editor, track_id, generator| {
        ed.apply(Command::AddClip {
            track_id,
            media_id: None,
            source_sequence_id: None,
            generator: Some(generator),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(2.0)),
            audio_track_id: None,
        })
        .unwrap()[0]
    };
    let solid = clip(&mut ed, back, Generator::Solid);
    let grey = 32.0 / 255.0;
    let mut t = Title { ed, clip: 0 };
    t.set_on(solid, "color", Value::Color(Color { r: grey, g: grey, b: grey, a: 1.0 }));
    t.clip = clip(&mut t.ed, front, Generator::Text);
    t.set("text", Value::Text(text.into()));
    t.set("font", Value::Text("Hack".into()));
    t.set("font_size", Value::Number(40.0));
    t
}

impl Title {
    fn set_on(&mut self, clip_id: Id, name: &str, value: Value) {
        self.ed.apply(Command::SetClipProp { clip_id, name: name.into(), value }).unwrap();
    }

    fn set(&mut self, name: &str, value: Value) {
        self.set_on(self.clip, name, value);
    }

    fn render(&self, scale: f64) -> (Frame, Rendered) {
        let main = self.ed.project().main().id;
        let rendered =
            render_sequence(gpu(), self.ed.project(), registry(), main, Time::from_secs(1.0), scale, &mut NoMedia)
                .unwrap();
        (rendered.image.download(gpu()).unwrap(), rendered)
    }

    fn frame(&self) -> Frame {
        let (frame, rendered) = self.render(1.0);
        assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        frame
    }
}

/// La boîte des pixels qui ne sont pas le fond : (x0, y0, x1, y1) inclus.
fn ink(frame: &Frame) -> Option<(u32, u32, u32, u32)> {
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for y in 0..frame.height {
        for x in 0..frame.width {
            if frame.pixel(x, y).iter().zip(BG).any(|(a, b)| a.abs_diff(b) > 8) {
                found = Some(match found {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
    }
    found
}

fn count(frame: &Frame, want: impl Fn([u8; 4]) -> bool) -> usize {
    (0..frame.height)
        .flat_map(|y| (0..frame.width).map(move |x| (x, y)))
        .filter(|&(x, y)| want(frame.pixel(x, y)))
        .count()
}

#[test]
fn a_title_is_centered_on_its_position_and_moves_with_it() {
    let mut t = title("KINO");
    let (x0, y0, x1, y1) = ink(&t.frame()).expect("du texte");
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    assert!((cx - W as f64 / 2.0).abs() <= 2.0, "centre x {cx}");
    // Des capitales : leur centre est un peu au-dessus de celui de la ligne (place des jambages).
    assert!((cy - H as f64 / 2.0).abs() <= 8.0, "centre y {cy}");
    assert!(x1 - x0 > 80 && y1 - y0 > 20, "taille {:?}", (x1 - x0, y1 - y0));
    assert!(count(&t.frame(), |p| p[0] > 250 && p[1] > 250 && p[2] > 250) > 100, "lettres blanches");

    t.set("position", Value::Point(Point { x: 60.0, y: -30.0 }));
    let (m0, n0, m1, n1) = ink(&t.frame()).unwrap();
    assert_eq!((m0, n0, m1, n1), (x0 + 60, y0 - 30, x1 + 60, y1 - 30));
}

#[test]
fn a_preview_at_half_scale_draws_the_text_at_half_size() {
    let t = title("KINO");
    let (x0, y0, x1, y1) = ink(&t.frame()).unwrap();
    let (half, _) = t.render(0.5);
    assert_eq!((half.width, half.height), (W / 2, H / 2));
    let (h0, k0, h1, k1) = ink(&half).unwrap();
    // À un pixel adouci près en haut et en bas.
    let close = |a: u32, b: u32| (a as f64 - b as f64 / 2.0).abs() <= 3.0;
    assert!(close(h1 - h0, x1 - x0) && close(k1 - k0, y1 - y0), "{:?} contre {:?}", (h0, k0, h1, k1), (x0, y0, x1, y1));
}

#[test]
fn the_outline_surrounds_the_letters() {
    let mut t = title("KINO");
    let red = |p: [u8; 4]| p[0] > 200 && p[1] < 60 && p[2] < 60;
    let plain = t.frame();
    assert_eq!(count(&plain, red), 0);
    t.set("outline_width", Value::Number(4.0));
    t.set("outline_color", Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }));
    let outlined = t.frame();
    assert!(count(&outlined, red) > 300, "contour rouge");
    let (a0, b0, a1, b1) = ink(&plain).unwrap();
    let (c0, d0, c1, d1) = ink(&outlined).unwrap();
    // Le contour déborde de 4 pixels de chaque côté (à un pixel près, pour le bord adouci).
    for (wide, narrow) in
        [(a0 as i64 - c0 as i64), (b0 as i64 - d0 as i64), (c1 as i64 - a1 as i64), (d1 as i64 - b1 as i64)]
            .iter()
            .map(|d| (*d, 4))
    {
        assert!((wide - narrow).abs() <= 1, "débord {wide}");
    }
    // Les lettres restent blanches au milieu de leur contour.
    assert!(count(&outlined, |p| p[0] > 250 && p[1] > 250 && p[2] > 250) > 100);
}

#[test]
fn reveal_writes_the_text_from_the_start() {
    let mut t = title("ABCDEFGH");
    let (x0, _, x1, _) = ink(&t.frame()).unwrap();
    t.set("reveal", Value::Number(0.0));
    assert_eq!(ink(&t.frame()), None, "rien d'écrit");
    t.set("reveal", Value::Number(0.5));
    let (h0, _, h1, _) = ink(&t.frame()).unwrap();
    // Les quatre premières lettres, à leur place définitive (le texte ne se recentre pas).
    assert!(h0.abs_diff(x0) <= 1, "{h0} contre {x0}");
    assert!(h1 < (x0 + x1) / 2 + 2 && h1 > (x0 + x1) / 2 - 12, "{h1} : moitié de {x0}..{x1}");
}

#[test]
fn reveal_animates_like_a_typewriter() {
    let mut t = title("ABCDEFGH");
    for (at, v) in [(0.0, 0.0), (2.0, 1.0)] {
        let command = Command::SetClipKeyframe {
            clip_id: t.clip,
            prop: "reveal".into(),
            time: Time::from_secs(at),
            value: Value::Number(v),
            interp: Interp::Linear,
        };
        t.ed.apply(command).unwrap();
    }
    // À 1 s sur 2 : la moitié des lettres.
    let half = ink(&t.frame()).unwrap();
    t.set("reveal", Value::Number(0.5));
    assert_eq!(ink(&t.frame()).unwrap(), half);
}

#[test]
fn alignment_letter_spacing_and_lines() {
    let mut t = title("LONGUE LIGNE\nCOURT");
    let left_of = |frame: &Frame, rows: std::ops::Range<u32>| {
        rows.flat_map(|y| (0..W).map(move |x| (x, y)))
            .filter(|&(x, y)| frame.pixel(x, y).iter().zip(BG).any(|(a, b)| a.abs_diff(b) > 8))
            .map(|(x, _)| x)
            .min()
    };
    let (_, y0, _, y1) = ink(&t.frame()).unwrap();
    let mid = (y0 + y1) / 2;
    t.set("align", Value::Text("left".into()));
    let frame = t.frame();
    let (long, short) = (left_of(&frame, y0..mid).unwrap(), left_of(&frame, mid..y1 + 1).unwrap());
    assert!(long.abs_diff(short) <= 2, "à gauche : {long} et {short}");
    t.set("align", Value::Text("center".into()));
    let frame = t.frame();
    let (long, short) = (left_of(&frame, y0..mid).unwrap(), left_of(&frame, mid..y1 + 1).unwrap());
    assert!(short > long + 40, "centré : {long} et {short}");

    // L'espacement s'ajoute entre les lettres d'un mot : 10 lettres, 9 écarts de 4 px.
    let mut t = title("ESPACEMENT");
    let (x0, _, x1, _) = ink(&t.frame()).unwrap();
    t.set("letter_spacing", Value::Number(4.0));
    let (s0, _, s1, _) = ink(&t.frame()).unwrap();
    let grown = (s1 - s0) as i64 - (x1 - x0) as i64;
    assert!((35..=37).contains(&grown), "élargi de {grown}");
    t.set("letter_spacing", Value::Number(-2.0));
    let (n0, _, n1, _) = ink(&t.frame()).unwrap();
    assert!((n1 - n0) < (x1 - x0), "resserré");
}

#[test]
fn a_missing_font_is_replaced_and_reported() {
    let mut t = title("KINO");
    t.set("font", Value::Text("Police Qui N'existe Pas".into()));
    let (frame, rendered) = t.render(1.0);
    assert!(ink(&frame).is_some(), "le texte est quand même là");
    assert!(rendered.warnings.iter().any(|w| w.contains("Police Qui N'existe Pas")), "{:?}", rendered.warnings);
}

#[test]
fn an_empty_text_draws_nothing() {
    let mut t = title("");
    assert_eq!(ink(&t.frame()), None);
    t.set("text", Value::Text("   ".into()));
    assert_eq!(ink(&t.frame()), None);
}

#[test]
fn reference_image() {
    let mut t = title("Kino\nTitre animé");
    t.set("outline_width", Value::Number(3.0));
    t.set("outline_color", Value::Color(Color { r: 0.9, g: 0.3, b: 0.1, a: 1.0 }));
    t.set("color", Value::Color(Color { r: 1.0, g: 0.95, b: 0.8, a: 1.0 }));
    t.set("line_height", Value::Number(1.1));
    t.set("rotation", Value::Number(-5.0));
    let frame = t.frame();
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "reference", "texte.png"].iter().collect();
    if std::env::var_os("KINO_UPDATE_REFERENCES").is_some_and(|v| v == "1") {
        write_png(&path, &frame).unwrap();
        return;
    }
    let want = read_png(&path).unwrap_or_else(|e| {
        panic!("{e} : lancer une fois avec KINO_UPDATE_REFERENCES=1, puis regarder l'image avant de la garder")
    });
    assert_eq!((frame.width, frame.height), (want.width, want.height));
    let worst = frame.pixels.iter().zip(&want.pixels).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 3, "écart de {worst} niveaux avec {}", path.display());
}
