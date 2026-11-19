//! Masques et caches de piste, rendus sur la carte : formes nettes sans
//! escalier, contour progressif, inversion et combinaisons, tracés de Bézier,
//! masques qui suivent le calque et qui s'animent ; caches alpha et luma ; une
//! image de référence (`tests/reference/masques.png`, régénérée par
//! `KINO_UPDATE_REFERENCES=1` après l'avoir regardée).

use kino_core::*;
use kino_media::Frame;
use kino_render::{read_png, render_sequence, write_png, EffectRegistry, FrameSource, Gpu};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn registry() -> &'static EffectRegistry {
    static REGISTRY: OnceLock<EffectRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| EffectRegistry::builtin().0)
}

/// Aucun média dans ces tests.
struct NoMedia;

impl FrameSource for NoMedia {
    fn frame(&mut self, media: &Media, _: Time, _: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        Err(format!("{} : pas de média dans ce test", media.path))
    }
}

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn pt(x: f64, y: f64) -> Value {
    Value::Point(Point { x, y })
}

const W: u32 = 200;
const H: u32 = 100;

/// Une séquence de 200×100 et des pistes vidéo.
struct Scene {
    ed: Editor,
    tracks: Vec<Id>,
}

impl Scene {
    fn new(tracks: usize) -> Scene {
        Scene::sized(tracks, W, H)
    }

    fn sized(tracks: usize, width: u32, height: u32) -> Scene {
        let mut ed = Editor::new(Project::new("masques"));
        let main = ed.project().main().id;
        ed.apply(Command::SetSequence {
            sequence_id: main,
            name: None,
            width: Some(width),
            height: Some(height),
            fps: None,
        })
        .unwrap();
        let tracks = (0..tracks)
            .map(|_| ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0])
            .collect();
        Scene { ed, tracks }
    }

    /// Une couleur unie sur toute la séquence, pendant 2 s.
    fn solid(&mut self, track: usize, (r, g, b): (f64, f64, f64)) -> Id {
        let id = self
            .ed
            .apply(Command::AddClip {
                track_id: self.tracks[track],
                media_id: None,
                source_sequence_id: None,
                generator: Some(Generator::Solid),
                start: Time::ZERO,
                source_in: None,
                duration: Some(secs(2.0)),
                audio_track_id: None,
            })
            .unwrap()[0];
        self.set(id, "color", Value::Color(Color { r, g, b, a: 1.0 }));
        id
    }

    fn set(&mut self, clip_id: Id, name: &str, value: Value) {
        self.ed.apply(Command::SetClipProp { clip_id, name: name.into(), value }).unwrap();
    }

    fn mask(&mut self, clip_id: Id, shape: MaskShape, props: &[(&str, Value)]) -> Id {
        let props: BTreeMap<String, Value> = props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        self.ed.apply(Command::AddMask { clip_id, shape, mode: MaskMode::Add, inverted: false, props }).unwrap()[0]
    }

    fn mode(&mut self, clip_id: Id, mask_id: Id, mode: Option<MaskMode>, inverted: Option<bool>) {
        self.ed.apply(Command::SetMask { clip_id, mask_id, mode, inverted }).unwrap();
    }

    fn frame_at(&self, at: f64) -> Frame {
        let main = self.ed.project().main().id;
        let rendered =
            render_sequence(gpu(), self.ed.project(), registry(), main, secs(at), 1.0, &mut NoMedia).unwrap();
        assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
        rendered.image.download(gpu()).unwrap()
    }

    fn frame(&self) -> Frame {
        self.frame_at(0.0)
    }
}

fn alpha(frame: &Frame, x: u32, y: u32) -> u8 {
    frame.pixel(x, y)[3]
}

/// Nombre de pixels plus qu'à moitié visibles.
fn visible(frame: &Frame) -> usize {
    (0..frame.height)
        .flat_map(|y| (0..frame.width).map(move |x| (x, y)))
        .filter(|&(x, y)| alpha(frame, x, y) > 127)
        .count()
}

const GREEN: (f64, f64, f64) = (0.0, 1.0, 0.0);

#[test]
fn a_rectangle_keeps_exactly_its_area() {
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    // 100×50 au centre : de x 50 à 150, de y 25 à 75, sur les bords des pixels.
    s.mask(clip, MaskShape::Rectangle, &[("size", pt(100.0, 50.0))]);
    let f = s.frame();
    for y in 0..H {
        for x in 0..W {
            let inside = (50..150).contains(&x) && (25..75).contains(&y);
            let want = if inside { [0, 255, 0, 255] } else { [0; 4] };
            assert_eq!(f.pixel(x, y), want, "({x}, {y})");
        }
    }
}

#[test]
fn an_ellipse_has_a_smooth_edge_without_steps() {
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Ellipse, &[("size", pt(80.0, 80.0))]);
    let f = s.frame();
    assert_eq!(alpha(&f, 100, 50), 255, "le centre");
    assert_eq!(alpha(&f, 100, 12), 255, "près du haut, dedans (rayon 40)");
    assert_eq!(alpha(&f, 100, 8), 0, "au-dessus");
    assert_eq!(alpha(&f, 70, 20), 0, "le coin de la boîte n'est pas dans le cercle");
    // Le bord : des pixels à demi couverts (anticrénelage), et pas plus d'un pixel de large.
    let edge: Vec<u8> = (0..W).map(|x| alpha(&f, x, 50)).filter(|a| *a > 0 && *a < 255).collect();
    assert!(!edge.is_empty() && edge.len() <= 4, "bord : {edge:?}");
    let area = visible(&f) as f64;
    let disk = std::f64::consts::PI * 40.0 * 40.0;
    assert!((area - disk).abs() / disk < 0.02, "aire {area} pour {disk}");
}

#[test]
fn feather_softens_across_the_edge() {
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Rectangle, &[("size", pt(100.0, 60.0)), ("feather", Value::Number(20.0))]);
    let f = s.frame();
    // Le bord gauche est à x = 50 : à cheval dessus, 10 px de chaque côté.
    assert_eq!(alpha(&f, 100, 50), 255, "le centre");
    assert_eq!(alpha(&f, 30, 50), 0, "20 px dehors");
    assert_eq!(alpha(&f, 70, 50), 255, "20 px dedans");
    let at = |x| alpha(&f, x, 50);
    assert!((100..=160).contains(&at(50)), "sur le bord : {}", at(50));
    assert!(at(42) < at(46) && at(46) < at(50) && at(50) < at(54) && at(54) < at(58), "une rampe qui monte");
}

#[test]
fn expansion_inversion_and_combinations() {
    // Agrandi de 10 px : 120×70.
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Rectangle, &[("size", pt(100.0, 50.0)), ("expansion", Value::Number(10.0))]);
    assert_eq!(visible(&s.frame()), 120 * 70 - 4 * 25 + 4 * 25 - 4 * 21, "coins arrondis par l'agrandissement");

    // Inversé : tout sauf le rectangle.
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    let m = s.mask(clip, MaskShape::Rectangle, &[("size", pt(100.0, 50.0))]);
    s.mode(clip, m, None, Some(true));
    let f = s.frame();
    assert_eq!(visible(&f), (W * H - 100 * 50) as usize);
    assert_eq!(alpha(&f, 100, 50), 0);

    // Un grand rectangle moins un petit : un cadre ; avec intersection : le petit seul.
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Rectangle, &[("size", pt(160.0, 80.0))]);
    let hole = s.mask(clip, MaskShape::Rectangle, &[("size", pt(40.0, 20.0))]);
    s.mode(clip, hole, Some(MaskMode::Subtract), None);
    let f = s.frame();
    assert_eq!(visible(&f), 160 * 80 - 40 * 20);
    assert_eq!(alpha(&f, 100, 50), 0, "le trou");
    assert_eq!(alpha(&f, 30, 50), 255, "le cadre");
    s.mode(clip, hole, Some(MaskMode::Intersect), None);
    assert_eq!(visible(&s.frame()), 40 * 20);

    // Un premier masque qui retire part du calque entier ; l'opacité affaiblit le masque.
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    let m = s.mask(clip, MaskShape::Rectangle, &[("size", pt(100.0, 50.0)), ("opacity", Value::Number(0.5))]);
    s.mode(clip, m, Some(MaskMode::Subtract), None);
    let f = s.frame();
    assert_eq!(alpha(&f, 10, 10), 255);
    assert!((120..=136).contains(&alpha(&f, 100, 50)), "à moitié retiré : {}", alpha(&f, 100, 50));
}

#[test]
fn paths_fill_by_winding_and_curve_with_their_handles() {
    // Un triangle : pointe en haut au centre, base en bas.
    let triangle = vec![PathPoint::corner(0.0, -40.0), PathPoint::corner(40.0, 40.0), PathPoint::corner(-40.0, 40.0)];
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Path, &[("path", Value::Path(triangle.clone()))]);
    let f = s.frame();
    assert_eq!(alpha(&f, 100, 80), 255, "près de la base");
    assert_eq!(alpha(&f, 75, 20), 0, "à gauche de la pointe");
    let area = visible(&f) as f64;
    assert!((area - 3200.0).abs() < 60.0, "aire du triangle {area} (3200 attendus)");

    // Un losange dont les côtés sont tirés vers l'extérieur par les poignées : plus grand.
    let diamond = |h: f64| {
        let mut points = vec![
            PathPoint::corner(0.0, -40.0),
            PathPoint::corner(40.0, 0.0),
            PathPoint::corner(0.0, 40.0),
            PathPoint::corner(-40.0, 0.0),
        ];
        for (i, p) in points.iter_mut().enumerate() {
            // Poignées perpendiculaires au rayon : un cercle approché.
            let (x, y) = [(h, 0.0), (0.0, h), (-h, 0.0), (0.0, -h)][i];
            p.handle_out = Point { x, y };
            p.handle_in = Point { x: -x, y: -y };
        }
        Value::Path(points)
    };
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Path, &[("path", diamond(22.0))]);
    let area = visible(&s.frame()) as f64;
    let disk = std::f64::consts::PI * 40.0 * 40.0;
    assert!((area - disk).abs() / disk < 0.03, "cercle de Bézier : {area} pour {disk}");

    // Sens inverse (sommets dans l'autre ordre) : même zone.
    let mut reversed = triangle;
    reversed.reverse();
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    s.mask(clip, MaskShape::Path, &[("path", Value::Path(reversed))]);
    assert!((visible(&s.frame()) as f64 - 3200.0).abs() < 60.0);
}

#[test]
fn a_mask_follows_its_layer_and_animates() {
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    let m = s.mask(clip, MaskShape::Rectangle, &[("size", pt(20.0, 20.0))]);
    // Le calque bouge de 50 px à droite : le masque le suit.
    s.set(clip, "position", pt(50.0, 0.0));
    let f = s.frame();
    assert_eq!(alpha(&f, 150, 50), 255);
    assert_eq!(alpha(&f, 100, 50), 0);
    // Agrandi deux fois : le carré aussi.
    s.set(clip, "scale", pt(2.0, 2.0));
    assert_eq!(visible(&s.frame()), 40 * 40);

    // La taille animée : 20 px à 0 s, 60 px à 1 s.
    let mut s = Scene::new(1);
    let clip = s.solid(0, GREEN);
    let m2 = s.mask(clip, MaskShape::Rectangle, &[]);
    let key = |t: f64, size: f64| Keyframe { time: secs(t), value: pt(size, size), interp: Interp::Linear };
    s.ed.apply(Command::SetMaskAnimation {
        clip_id: clip,
        mask_id: m2,
        prop: "size".into(),
        keys: vec![key(0.0, 20.0), key(1.0, 60.0)],
    })
    .unwrap();
    assert_eq!(visible(&s.frame_at(0.0)), 20 * 20);
    assert_eq!(visible(&s.frame_at(0.5)), 40 * 40);
    assert_eq!(visible(&s.frame_at(1.5)), 60 * 60);
    let _ = m;
}

#[test]
fn track_mattes_use_the_layer_above_and_hide_it() {
    // V1 vert avec un cache ; V2 rouge, réduit à un rectangle par un masque : il sert de cache.
    let scene = |mode: &str| {
        let mut s = Scene::new(2);
        let base = s.solid(0, GREEN);
        let cache = s.solid(1, (1.0, 0.0, 0.0));
        s.mask(cache, MaskShape::Rectangle, &[("size", pt(100.0, 50.0))]);
        s.set(base, "matte", Value::Text(mode.into()));
        s
    };
    let f = scene("alpha").frame();
    assert_eq!(f.pixel(100, 50), [0, 255, 0, 255], "le vert, là où le cache est opaque ; le rouge n'est pas dessiné");
    assert_eq!(f.pixel(10, 10), [0; 4]);
    let f = scene("alpha_inverted").frame();
    assert_eq!(f.pixel(100, 50), [0; 4]);
    assert_eq!(f.pixel(10, 10), [0, 255, 0, 255]);

    // Luma : le rouge pur a une luminance de 0,21 ; un cache blanc garde tout.
    let f = scene("luma").frame();
    let a = alpha(&f, 100, 50);
    assert!((45..=65).contains(&a), "rouge : luminance 0,2126 → {a}");
    let mut s = scene("luma");
    let cache = s.ed.project().main().tracks[1].clips[0].id;
    s.set(cache, "color", Value::Color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }));
    assert_eq!(s.frame().pixel(100, 50), [0, 255, 0, 255]);
    let f = scene("luma_inverted").frame();
    assert_eq!(f.pixel(10, 10), [0, 255, 0, 255], "pas de cache là : tout reste");

    // Pas de clip au-dessus à cet instant : un cache vide, rien de visible.
    let mut s = Scene::new(2);
    let base = s.solid(0, GREEN);
    s.set(base, "matte", Value::Text("alpha".into()));
    assert_eq!(visible(&s.frame()), 0);
}

#[test]
fn reference_image() {
    // Sur 320×180 : un dégradé, une ellipse adoucie, un trou en étoile net, une bande inversée.
    let mut s = Scene::sized(2, 320, 180);
    let back = s.solid(0, (0.1, 0.1, 0.15));
    let _ = back;
    let clip = s.solid(1, (1.0, 0.7, 0.2));
    s.mask(clip, MaskShape::Ellipse, &[("size", pt(260.0, 150.0)), ("feather", Value::Number(30.0))]);
    let star: Vec<PathPoint> = (0..10)
        .map(|i| {
            let angle = std::f64::consts::PI * (i as f64 / 5.0 - 0.5);
            let r = if i % 2 == 0 { 55.0 } else { 22.0 };
            PathPoint::corner(r * angle.cos(), r * angle.sin())
        })
        .collect();
    let hole = s.mask(clip, MaskShape::Path, &[("path", Value::Path(star))]);
    s.mode(clip, hole, Some(MaskMode::Subtract), None);
    let mut blob =
        vec![PathPoint::corner(-150.0, 60.0), PathPoint::corner(-90.0, 85.0), PathPoint::corner(-150.0, 85.0)];
    blob[0].handle_out = Point { x: 40.0, y: -20.0 };
    s.mask(clip, MaskShape::Path, &[("path", Value::Path(blob)), ("feather", Value::Number(6.0))]);
    s.mask(
        clip,
        MaskShape::Rectangle,
        &[("center", pt(110.0, -60.0)), ("size", pt(70.0, 40.0)), ("roundness", Value::Number(12.0))],
    );
    let frame = s.frame();
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "reference", "masques.png"].iter().collect();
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
