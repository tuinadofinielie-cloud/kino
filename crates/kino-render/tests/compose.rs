//! Composition d'une séquence, sur des images fabriquées (sans ffmpeg).

use kino_core::*;
use kino_media::Frame;
use kino_render::{render_sequence, EffectRegistry, FrameSource, Gpu, Rendered};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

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

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

type Maker = Box<dyn Fn(Time) -> Frame>;

/// Médias fabriqués : chemin → image selon l'instant de la source.
#[derive(Default)]
struct Fake {
    media: HashMap<String, Maker>,
    asked: Vec<(String, Time)>,
    sizes: Vec<Option<(u32, u32)>>,
}

impl FrameSource for Fake {
    fn frame(&mut self, media: &Media, t: Time, size: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        self.asked.push((media.path.clone(), t));
        self.sizes.push(size);
        match self.media.get(&media.path) {
            Some(make) => Ok(Arc::new(make(t))),
            None => Err(format!("{} illisible", media.path)),
        }
    }
}

fn plain(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| pixel(x, y)).collect();
    Frame { width, height, pixels }
}

/// Projet dont la séquence principale fait 16×8 à 30 i/s.
fn editor() -> Editor {
    let mut ed = Editor::new(Project::new("rendu"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: main, name: None, width: Some(16), height: Some(8), fps: None })
        .unwrap();
    ed
}

fn track(ed: &mut Editor, sequence_id: Option<Id>) -> Id {
    ed.apply(Command::AddTrack { sequence_id, kind: TrackKind::Video, name: None }).unwrap()[0]
}

fn import(ed: &mut Editor, path: &str, kind: MediaKind, size: (u32, u32)) -> Id {
    let duration = (kind == MediaKind::Video).then(|| secs(10.0));
    let fps = (kind == MediaKind::Video).then(|| Fps::new(30, 1));
    ed.apply(Command::ImportMedia {
        path: path.into(),
        kind,
        duration,
        width: Some(size.0),
        height: Some(size.1),
        fps,
        has_audio: Some(false),
    })
    .unwrap()[0]
}

fn add(ed: &mut Editor, track_id: Id, source: Source, start: f64, source_in: f64, duration: f64) -> Id {
    let (media_id, source_sequence_id, generator) = match source {
        Source::Media(id) => (Some(id), None, None),
        Source::Sequence(id) => (None, Some(id), None),
        Source::Generator(g) => (None, None, Some(g)),
    };
    ed.apply(Command::AddClip {
        track_id,
        media_id,
        source_sequence_id,
        generator,
        start: secs(start),
        source_in: Some(secs(source_in)),
        duration: Some(secs(duration)),
        audio_track_id: None,
    })
    .unwrap()[0]
}

fn solid(ed: &mut Editor, track_id: Id, start: f64, duration: f64, color: (f64, f64, f64)) -> Id {
    let id = add(ed, track_id, Source::Generator(Generator::Solid), start, 0.0, duration);
    let (r, g, b) = color;
    set(ed, id, "color", Value::Color(Color { r, g, b, a: 1.0 }));
    id
}

fn set(ed: &mut Editor, clip_id: Id, name: &str, value: Value) {
    ed.apply(Command::SetClipProp { clip_id, name: name.into(), value }).unwrap();
}

fn pt(x: f64, y: f64) -> Value {
    Value::Point(Point { x, y })
}

fn render(ed: &Editor, at: f64, scale: f64, frames: &mut Fake) -> Rendered {
    render_sequence(gpu(), ed.project(), registry(), ed.project().main().id, secs(at), scale, frames).unwrap()
}

fn pixels(ed: &Editor, at: f64, frames: &mut Fake) -> Frame {
    render(ed, at, 1.0, frames).image.download(gpu()).unwrap()
}

fn close(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// Les pixels de `frame` égaux à `inside` dans le rectangle [x0, x1) × [y0, y1), et transparents ailleurs.
fn assert_rect(frame: &Frame, (x0, y0, x1, y1): (u32, u32, u32, u32), inside: [u8; 4]) {
    for y in 0..frame.height {
        for x in 0..frame.width {
            let want = if (x0..x1).contains(&x) && (y0..y1).contains(&y) { inside } else { [0; 4] };
            assert!(close(frame.pixel(x, y), want), "({x}, {y}) : lu {:?}, attendu {want:?}", frame.pixel(x, y));
        }
    }
}

const GREEN: [u8; 4] = [0, 255, 0, 255];

#[test]
fn tracks_stack_from_the_first_to_the_last() {
    let mut ed = editor();
    let mut frames = Fake::default();
    // Rien du tout : transparent.
    let empty = pixels(&ed, 0.0, &mut frames);
    assert_eq!((empty.width, empty.height), (16, 8));
    assert!(empty.pixels.iter().all(|&v| v == 0));

    let low = track(&mut ed, None);
    let high = track(&mut ed, None);
    solid(&mut ed, low, 0.0, 2.0, (1.0, 0.0, 0.0));
    let blue = solid(&mut ed, high, 0.0, 1.0, (0.0, 0.0, 1.0));
    assert!(close(pixels(&ed, 0.5, &mut frames).pixel(3, 3), [0, 0, 255, 255]));
    // Après la fin du bleu, le rouge reparaît.
    assert!(close(pixels(&ed, 1.5, &mut frames).pixel(3, 3), [255, 0, 0, 255]));

    // À demi transparent, en lumière linéaire : 0,5 de chaque, soit 188 en sRGB.
    set(&mut ed, blue, "opacity", Value::Number(0.5));
    assert!(close(pixels(&ed, 0.5, &mut frames).pixel(3, 3), [188, 0, 188, 255]));

    // Une piste vidéo coupée ne se voit plus.
    ed.apply(Command::SetTrackFlags { track_id: high, muted: Some(true), locked: None }).unwrap();
    assert!(close(pixels(&ed, 0.5, &mut frames).pixel(3, 3), [255, 0, 0, 255]));
}

#[test]
fn clips_are_moved_scaled_and_turned() {
    let mut ed = editor();
    let v = track(&mut ed, None);
    // Image 4×4 verte : au centre de la séquence 16×8, elle occupe x 6..10, y 2..6.
    let media = import(&mut ed, "vert.png", MediaKind::Image, (4, 4));
    let mut frames = Fake::default();
    frames.media.insert("vert.png".into(), Box::new(|_| plain(4, 4, |_, _| GREEN)));
    let clip = add(&mut ed, v, Source::Media(media), 0.0, 0.0, 1.0);
    assert_rect(&pixels(&ed, 0.0, &mut frames), (6, 2, 10, 6), GREEN);

    set(&mut ed, clip, "position", pt(4.0, -2.0));
    assert_rect(&pixels(&ed, 0.0, &mut frames), (10, 0, 14, 4), GREEN);

    set(&mut ed, clip, "position", pt(0.0, 0.0));
    set(&mut ed, clip, "scale", pt(2.0, 0.5));
    assert_rect(&pixels(&ed, 0.0, &mut frames), (4, 3, 12, 5), GREEN);

    // Demi-tour autour d'un pivot 2 px à droite du centre : le clip passe à droite du pivot.
    set(&mut ed, clip, "scale", pt(1.0, 1.0));
    set(&mut ed, clip, "anchor", pt(2.0, 0.0));
    assert_rect(&pixels(&ed, 0.0, &mut frames), (6, 2, 10, 6), GREEN);
    set(&mut ed, clip, "rotation", Value::Number(180.0));
    assert_rect(&pixels(&ed, 0.0, &mut frames), (10, 2, 14, 6), GREEN);
}

#[test]
fn a_quarter_turn_is_clockwise() {
    let mut ed = editor();
    let v = track(&mut ed, None);
    // 4×2 : moitié gauche rouge, moitié droite bleue.
    let media = import(&mut ed, "rb.png", MediaKind::Image, (4, 2));
    let mut frames = Fake::default();
    frames.media.insert(
        "rb.png".into(),
        Box::new(|_| plain(4, 2, |x, _| if x < 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })),
    );
    let clip = add(&mut ed, v, Source::Media(media), 0.0, 0.0, 1.0);
    set(&mut ed, clip, "rotation", Value::Number(90.0));
    // Debout, 2×4 sur x 7..9, y 2..6 : la gauche tourne vers le haut.
    let f = pixels(&ed, 0.0, &mut frames);
    for y in 0..8 {
        for x in 0..16 {
            let want = match (x, y) {
                (7..=8, 2..=3) => [255, 0, 0, 255],
                (7..=8, 4..=5) => [0, 0, 255, 255],
                _ => [0; 4],
            };
            assert!(close(f.pixel(x, y), want), "({x}, {y}) : {:?}", f.pixel(x, y));
        }
    }
}

/// Les formules du W3C sur des gris, en lumière linéaire.
#[test]
fn blend_modes_follow_the_formulas() {
    let srgb = |lin: f64| if lin <= 0.0031308 { lin * 12.92 } else { 1.055 * lin.powf(1.0 / 2.4) - 0.055 };
    let (b, s) = (0.6_f64, 0.3_f64);
    let expected = [
        ("normal", s),
        ("add", b + s),
        ("multiply", b * s),
        ("screen", b + s - b * s),
        ("overlay", 1.0 - 2.0 * (1.0 - b) * (1.0 - s)),
        ("darken", s),
        ("lighten", b),
        ("difference", b - s),
    ];
    assert_eq!(expected.len(), BLEND_MODES.len());
    let mut frames = Fake::default();
    for (mode, want) in expected {
        let mut ed = editor();
        let (low, high) = (track(&mut ed, None), track(&mut ed, None));
        solid(&mut ed, low, 0.0, 1.0, (srgb(b), srgb(b), srgb(b)));
        let top = solid(&mut ed, high, 0.0, 1.0, (srgb(s), srgb(s), srgb(s)));
        set(&mut ed, top, "blend_mode", Value::Text(mode.into()));
        let values = render(&ed, 0.0, 1.0, &mut frames).image.read_linear(gpu()).unwrap();
        let [r, _, _, a] = values[0];
        assert!((r as f64 - want).abs() < 0.004 && a == 1.0, "{mode} : {r} au lieu de {want}");
    }
    // Sur du vide, quel que soit le mode, le calque se montre tel quel.
    let mut ed = editor();
    let v = track(&mut ed, None);
    let top = solid(&mut ed, v, 0.0, 1.0, (srgb(s), srgb(s), srgb(s)));
    set(&mut ed, top, "blend_mode", Value::Text("multiply".into()));
    let values = render(&ed, 0.0, 1.0, &mut frames).image.read_linear(gpu()).unwrap();
    assert!((values[0][0] as f64 - s).abs() < 0.004, "{:?}", values[0]);
}

#[test]
fn video_frames_follow_trim_and_speed() {
    let mut ed = editor();
    let v = track(&mut ed, None);
    let media = import(&mut ed, "film.mp4", MediaKind::Video, (16, 8));
    let mut frames = Fake::default();
    // Le rouge dit le numéro de l'image (30 par seconde).
    frames.media.insert(
        "film.mp4".into(),
        Box::new(|t| {
            let index = (t.0 as i128 * 30 / TICKS_PER_SECOND as i128) as u8;
            plain(16, 8, move |_, _| [index, 0, 0, 255])
        }),
    );
    let clip = add(&mut ed, v, Source::Media(media), 1.0, 2.0, 2.0);
    // 1,5 s sur la timeline = 0,5 s dans le clip = 2,5 s de la source = image 75.
    render(&ed, 1.5, 1.0, &mut frames);
    assert_eq!(frames.asked.last().unwrap(), &("film.mp4".to_string(), secs(2.5)));
    // Avant le clip : rien n'est demandé.
    frames.asked.clear();
    let f = pixels(&ed, 0.5, &mut frames);
    assert!(frames.asked.is_empty() && f.pixels.iter().all(|&v| v == 0));

    ed.apply(Command::SetClipSpeed { clip_id: clip, speed: Speed::from_ratio(2.0), keep_duration: true }).unwrap();
    render(&ed, 1.5, 1.0, &mut frames);
    assert_eq!(frames.asked.last().unwrap().1, secs(3.0));

    // À l'envers, au début du clip : l'image qui finit au bout de la plage (2 + 4 = 6 s).
    ed.apply(Command::SetClipSpeed { clip_id: clip, speed: Speed::from_ratio(-2.0), keep_duration: true }).unwrap();
    render(&ed, 1.0, 1.0, &mut frames);
    assert_eq!(frames.asked.last().unwrap().1, Time(secs(6.0).0 - 1));
    assert_eq!(pixels(&ed, 1.0, &mut frames).pixel(0, 0), [179, 0, 0, 255]);
}

#[test]
fn transitions_mix_the_two_clips() {
    let mut ed = editor();
    let v = track(&mut ed, None);
    let red = solid(&mut ed, v, 0.0, 2.0, (1.0, 0.0, 0.0));
    solid(&mut ed, v, 2.0, 2.0, (0.0, 0.0, 1.0));
    let id = ed
        .apply(Command::AddTransition {
            clip_id: red,
            kind: "cross_dissolve".into(),
            duration: secs(1.0),
            align: CutAlign::Center,
            params: Default::default(),
        })
        .unwrap()[0];
    let mut frames = Fake::default();
    assert!(close(pixels(&ed, 1.4, &mut frames).pixel(0, 0), [255, 0, 0, 255]));
    // Au milieu : la moitié de chaque, en lumière linéaire.
    assert!(close(pixels(&ed, 2.0, &mut frames).pixel(0, 0), [188, 0, 188, 255]));
    assert!(close(pixels(&ed, 2.5, &mut frames).pixel(0, 0), [0, 0, 255, 255]));

    // Passage au noir : au quart, le rouge à moitié éteint.
    ed.apply(Command::RemoveTransition { transition_id: id }).unwrap();
    ed.apply(Command::AddTransition {
        clip_id: red,
        kind: "dip_to_black".into(),
        duration: secs(1.0),
        align: CutAlign::StartAtCut,
        params: Default::default(),
    })
    .unwrap();
    assert!(close(pixels(&ed, 2.25, &mut frames).pixel(0, 0), [188, 0, 0, 255]));
    assert!(close(pixels(&ed, 2.5, &mut frames).pixel(0, 0), [0, 0, 0, 255]));
    assert!(render(&ed, 2.25, 1.0, &mut frames).warnings.is_empty());
}

#[test]
fn unknown_transitions_and_missing_files_only_warn() {
    let mut ed = editor();
    let v = track(&mut ed, None);
    let red = solid(&mut ed, v, 0.0, 2.0, (1.0, 0.0, 0.0));
    solid(&mut ed, v, 2.0, 2.0, (0.0, 0.0, 1.0));
    ed.apply(Command::AddTransition {
        clip_id: red,
        kind: "tourbillon".into(),
        duration: secs(1.0),
        align: CutAlign::Center,
        params: Default::default(),
    })
    .unwrap();
    let top = track(&mut ed, None);
    let media = import(&mut ed, "perdu.png", MediaKind::Image, (4, 4));
    add(&mut ed, top, Source::Media(media), 0.0, 0.0, 4.0);
    let mut frames = Fake::default();
    let out = render(&ed, 2.0, 1.0, &mut frames);
    assert!(close(out.image.download(gpu()).unwrap().pixel(8, 4), [188, 0, 188, 255]));
    assert_eq!(out.warnings.len(), 2, "{:?}", out.warnings);
    assert!(out.warnings[0].contains("tourbillon"), "{:?}", out.warnings);
    assert!(out.warnings[1].contains("perdu.png illisible"), "{:?}", out.warnings);
}

#[test]
fn nested_sequences_and_previews() {
    let mut ed = editor();
    // Séquence 8×4 entièrement verte, posée au centre de la principale (16×8).
    let inner = ed
        .apply(Command::AddSequence { name: None, width: Some(8), height: Some(4), fps: None, sample_rate: None })
        .unwrap()[0];
    let inner_track = track(&mut ed, Some(inner));
    solid(&mut ed, inner_track, 0.0, 5.0, (0.0, 1.0, 0.0));
    let v = track(&mut ed, None);
    add(&mut ed, v, Source::Sequence(inner), 0.0, 1.0, 2.0);
    let mut frames = Fake::default();
    assert_rect(&pixels(&ed, 0.5, &mut frames), (4, 2, 12, 6), GREEN);

    // Aperçu au quart de la surface : même mise en page.
    let small = render(&ed, 0.5, 0.5, &mut frames).image.download(gpu()).unwrap();
    assert_eq!((small.width, small.height), (8, 4));
    assert_rect(&small, (2, 1, 6, 3), GREEN);

    let main = ed.project().main().id;
    assert!(render_sequence(gpu(), ed.project(), registry(), main, secs(0.0), 0.0, &mut frames).is_err());
    assert!(render_sequence(gpu(), ed.project(), registry(), main, secs(0.0), f64::NAN, &mut frames).is_err());
    assert!(render_sequence(gpu(), ed.project(), registry(), 999, secs(0.0), 1.0, &mut frames).is_err());
}

/// Critère du jalon 2 : un fondu du blanc au noir passe, à mi-chemin, par
/// le gris à moitié de lumière (0,5 linéaire, 188 en sRGB), pas par 128.
#[test]
fn a_dissolve_from_white_to_black_is_half_light_halfway() {
    let mut ed = editor();
    let v = track(&mut ed, None);
    let white = solid(&mut ed, v, 0.0, 2.0, (1.0, 1.0, 1.0));
    solid(&mut ed, v, 2.0, 2.0, (0.0, 0.0, 0.0));
    ed.apply(Command::AddTransition {
        clip_id: white,
        kind: "cross_dissolve".into(),
        duration: secs(1.0),
        align: CutAlign::Center,
        params: Default::default(),
    })
    .unwrap();
    let mut frames = Fake::default();
    let out = render(&ed, 2.0, 1.0, &mut frames);
    let linear = out.image.read_linear(gpu()).unwrap()[0];
    assert!(linear[..3].iter().all(|v| (v - 0.5).abs() < 0.002) && linear[3] == 1.0, "{linear:?}");
    assert!(close(out.image.download(gpu()).unwrap().pixel(0, 0), [188, 188, 188, 255]));
}

/// Une photo plus grande que ce que la carte accepte : décodée réduite ; et si
/// la source ne réduit pas, le clip est sauté avec un avertissement.
#[test]
fn oversized_pictures_are_decoded_smaller_or_skipped() {
    let max = gpu().max_side();
    let mut ed = editor();
    let v = track(&mut ed, None);
    let media = import(&mut ed, "geante.png", MediaKind::Image, (max * 2, 4));
    add(&mut ed, v, Source::Media(media), 0.0, 0.0, 1.0);
    let mut frames = Fake::default();
    frames.media.insert("geante.png".into(), Box::new(|_| plain(1, 1, |_, _| GREEN)));
    render(&ed, 0.0, 1.0, &mut frames);
    // Deux fois trop large : décodée à la moitié, dans les limites de la carte.
    assert_eq!(frames.sizes.last().unwrap(), &Some((max, 2)));

    // Source qui rend la taille d'origine malgré la demande : avertissement, pas d'échec.
    struct Stubborn(u32);
    impl FrameSource for Stubborn {
        fn frame(&mut self, _: &Media, _: Time, _: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
            Ok(Arc::new(plain(self.0, 1, |_, _| GREEN)))
        }
    }
    let main = ed.project().main().id;
    let out = render_sequence(gpu(), ed.project(), registry(), main, secs(0.0), 1.0, &mut Stubborn(max + 1)).unwrap();
    assert!(out.warnings.iter().any(|w| w.contains("impossible")), "{:?}", out.warnings);
}
