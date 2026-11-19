//! Flou de mouvement : un carré qui file à 60 px par image laisse une traînée
//! de la longueur parcourue pendant l'obturateur, sans perdre de matière ; un
//! calque immobile reste net (et ne coûte rien de plus).

use kino_core::*;
use kino_media::Frame;
use kino_render::{render_sequence, EffectRegistry, FrameSource, Gpu};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn registry() -> &'static EffectRegistry {
    static REGISTRY: OnceLock<EffectRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| EffectRegistry::builtin().0)
}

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

/// 200×100 à 30 i/s ; une couleur unie blanche réduite à un carré de 20 px
/// par un masque. `moving` : il va de x −300 à +300 en 10 images (60 px par image).
fn scene(moving: bool, angle: f64) -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("flou"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: main, name: None, width: Some(200), height: Some(100), fps: None })
        .unwrap();
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(2.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let size: BTreeMap<String, Value> = [("size".to_string(), pt(20.0, 20.0))].into();
    ed.apply(Command::AddMask {
        clip_id: clip,
        shape: MaskShape::Rectangle,
        mode: MaskMode::Add,
        inverted: false,
        props: size,
    })
    .unwrap();
    if moving {
        let key = |t: f64, x: f64| Keyframe { time: secs(t), value: pt(x, 0.0), interp: Interp::Linear };
        ed.apply(Command::SetClipAnimation {
            clip_id: clip,
            prop: "position".into(),
            keys: vec![key(0.0, -300.0), key(10.0 / 30.0, 300.0)],
        })
        .unwrap();
    }
    ed.apply(Command::SetClipProp { clip_id: clip, name: "motion_blur".into(), value: Value::Number(angle) }).unwrap();
    (ed, clip)
}

/// L'image à l'image 5 (le carré passe au centre).
fn frame(ed: &Editor) -> Frame {
    let main = ed.project().main().id;
    let r = render_sequence(gpu(), ed.project(), registry(), main, secs(5.0 / 30.0), 1.0, &mut NoMedia).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    r.image.download(gpu()).unwrap()
}

/// Les alphas de la ligne du milieu.
fn row(f: &Frame) -> Vec<u8> {
    (0..f.width).map(|x| f.pixel(x, 50)[3]).collect()
}

fn ink(f: &Frame) -> f64 {
    f.pixels.chunks(4).map(|p| p[3] as f64 / 255.0).sum()
}

#[test]
fn without_blur_the_square_is_sharp() {
    let (ed, _) = scene(true, 0.0);
    let line = row(&frame(&ed));
    assert_eq!(line.iter().filter(|a| **a == 255).count(), 20);
    assert!(line.iter().all(|a| *a == 0 || *a == 255), "bord net : {line:?}");
}

#[test]
fn a_half_shutter_streaks_over_the_distance_travelled() {
    let (ed, _) = scene(true, 180.0);
    let f = frame(&ed);
    let line = row(&f);
    // 30 px parcourus pendant l'obturateur + 20 px de carré : une traînée d'environ 50 px.
    let lit = line.iter().filter(|a| **a > 8).count();
    assert!((44..=56).contains(&lit), "traînée de {lit} px : {line:?}");
    // Au centre, le carré n'a été là que 20/30 du temps.
    let middle = line[100] as f64 / 255.0;
    assert!((middle - 20.0 / 30.0).abs() < 0.08, "centre {middle}");
    // La matière est conservée : autant d'encre qu'avec le carré net.
    let sharp = ink(&frame(&scene(true, 0.0).0));
    assert!((ink(&f) - sharp).abs() / sharp < 0.04, "encre {} pour {sharp}", ink(&f));
    // Un obturateur plus ouvert, une traînée plus longue.
    let longer = row(&frame(&scene(true, 360.0).0)).iter().filter(|a| **a > 8).count();
    assert!(longer > lit + 20, "360° : {longer} px, 180° : {lit} px");
}

#[test]
fn a_still_layer_stays_sharp_with_blur_on() {
    let (ed, _) = scene(false, 180.0);
    let blurred = frame(&ed);
    let (sharp, _) = scene(false, 0.0);
    assert_eq!(blurred.pixels, frame(&sharp).pixels, "immobile : rien ne change");
}
