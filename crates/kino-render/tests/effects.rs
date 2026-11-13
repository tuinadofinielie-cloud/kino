//! Registre d'effets : chargement, refus motivés, effets de clip, calque
//! d'effets, transitions à paramètres. Les effets de test sont dans
//! `tests/effects/` (les bons servent aussi d'exemples).

use kino_core::*;
use kino_media::Frame;
use kino_render::{render_sequence, EffectKind, EffectRegistry, FrameSource, Gpu, Rendered};
use std::path::Path;
use std::sync::{Arc, OnceLock};

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn loaded() -> &'static (EffectRegistry, Vec<String>) {
    static REGISTRY: OnceLock<(EffectRegistry, Vec<String>)> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("effects");
        EffectRegistry::load(&[&dir])
    })
}

fn registry() -> &'static EffectRegistry {
    &loaded().0
}

struct NoMedia;

impl FrameSource for NoMedia {
    fn frame(&mut self, media: &Media, _: Time, _: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        Err(format!("{} : pas de média dans ces tests", media.path))
    }
}

/// Image 16×8 (ou à la taille demandée pour un aperçu) : moitié gauche
/// rouge, moitié droite verte.
struct Halves;

impl FrameSource for Halves {
    fn frame(&mut self, _: &Media, _: Time, size: Option<(u32, u32)>) -> Result<Arc<Frame>, String> {
        let (w, h) = size.unwrap_or((16, 8));
        let pixels = (0..w * h).flat_map(|i| if i % w < w / 2 { [255, 0, 0, 255] } else { [0, 255, 0, 255] }).collect();
        Ok(Arc::new(Frame { width: w, height: h, pixels }))
    }
}

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn editor() -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("effets"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: main, name: None, width: Some(16), height: Some(8), fps: None })
        .unwrap();
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    (ed, track)
}

fn generator(ed: &mut Editor, track_id: Id, generator: Generator, start: f64, duration: f64) -> Id {
    ed.apply(Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id: None,
        generator: Some(generator),
        start: secs(start),
        source_in: None,
        duration: Some(secs(duration)),
        audio_track_id: None,
    })
    .unwrap()[0]
}

fn red(ed: &mut Editor, track_id: Id, start: f64, duration: f64) -> Id {
    let id = generator(ed, track_id, Generator::Solid, start, duration);
    let value = Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
    ed.apply(Command::SetClipProp { clip_id: id, name: "color".into(), value }).unwrap();
    id
}

fn effect(ed: &mut Editor, clip_id: Id, kind: &str, params: &[(&str, Value)]) -> Id {
    let params = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    ed.apply(Command::AddEffect { clip_id, kind: kind.into(), params }).unwrap()[0]
}

fn render(ed: &Editor, at: f64, scale: f64, frames: &mut dyn FrameSource) -> Rendered {
    render_sequence(gpu(), ed.project(), registry(), ed.project().main().id, secs(at), scale, frames).unwrap()
}

fn pixel(ed: &Editor, at: f64) -> [u8; 4] {
    render(ed, at, 1.0, &mut NoMedia).image.download(gpu()).unwrap().pixel(3, 3)
}

fn close(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1)
}

fn color(r: f64, g: f64, b: f64) -> Value {
    Value::Color(Color { r, g, b, a: 1.0 })
}

#[test]
fn builtin_transitions_are_there() {
    let (builtin, problems) = EffectRegistry::builtin();
    assert!(problems.is_empty(), "{problems:?}");
    let names: Vec<_> = builtin.iter().map(|e| (e.name.as_str(), e.kind, e.origin.is_none())).collect();
    for name in ["cross_dissolve", "dip_to_black", "dip_to_white"] {
        assert!(names.contains(&(name, EffectKind::Transition, true)), "{name} manque : {names:?}");
    }
    // Le préambule est bien devant le code de l'auteur.
    assert!(builtin.get("cross_dissolve").unwrap().source().starts_with("// ---- Préambule de Kino"));
}

#[test]
fn bad_effects_are_reported_and_skipped() {
    let (registry, problems) = loaded();
    for good in ["invert", "tint", "shift", "fade_to"] {
        let spec = registry.get(good).unwrap_or_else(|| panic!("{good} pas chargé : {problems:?}"));
        assert!(spec.origin.as_ref().unwrap().ends_with(good));
    }
    // L'effet intégré garde son nom ; le doublon est écarté.
    assert!(registry.get("cross_dissolve").unwrap().origin.is_none());
    let expect = [
        ("bad_field", "colour"),
        ("bad_json", "effect.json"),
        ("bad_param", "valeur par défaut"),
        ("bad_shader", "ne se compile pas"),
        ("bad_workgroup", "8 × 8"),
        ("cross_dissolve", "déjà pris"),
        ("Mauvais-Nom", "nom de dossier invalide"),
        ("sans_shader", "shader.wgsl illisible"),
    ];
    assert_eq!(problems.len(), expect.len(), "{problems:#?}");
    for (name, words) in expect {
        let found = problems.iter().find(|p| p.starts_with(&format!("effet « {name} »")));
        let found = found.unwrap_or_else(|| panic!("rien sur {name} : {problems:#?}"));
        assert!(found.contains(words), "{name} : {found}");
        assert!(registry.get(name).is_none() || name == "cross_dissolve");
    }
    // Un shader qui ne compile pas : le message montre la ligne fautive.
    let broken = problems.iter().find(|p| p.contains("bad_shader")).unwrap();
    assert!(broken.contains("let x = ;") && broken.contains("préambule"), "{broken}");
    // Dossier absent : signalé, rien d'autre ne casse.
    let (only_builtin, problems) = EffectRegistry::load(&[Path::new("dossier/introuvable")]);
    assert!(only_builtin.get("cross_dissolve").is_some());
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn values_are_checked_against_the_manifest() {
    let tint = registry().get("tint").unwrap();
    assert!(tint.check("amount", &Value::Number(0.5)).is_ok());
    let e = tint.check("amount", &Value::Number(2.0)).unwrap_err();
    assert!(e.contains("entre 0 et 1"), "{e}");
    let e = tint.check("amount", &Value::Text("beaucoup".into())).unwrap_err();
    assert!(e.contains("attend un nombre"), "{e}");
    let e = tint.check("force", &Value::Number(1.0)).unwrap_err();
    assert!(e.contains("color, amount"), "{e}");
    let param = &tint.params[1];
    assert_eq!((param.name.as_str(), param.min, param.max), ("amount", Some(0.0), Some(1.0)));
}

#[test]
fn clip_effects_apply_in_order() {
    let (mut ed, v) = editor();
    let clip = red(&mut ed, v, 0.0, 2.0);
    effect(&mut ed, clip, "invert", &[]);
    assert!(close(pixel(&ed, 0.0), [0, 255, 255, 255]));
    // Teinte bleue puis inversion : jaune. (Inversion puis teinte donnerait du bleu.)
    let tint = ed
        .apply(Command::AddEffect {
            clip_id: clip,
            kind: "tint".into(),
            params: [("color".to_string(), color(0.0, 0.0, 1.0))].into(),
        })
        .unwrap()[0];
    assert!(close(pixel(&ed, 0.0), [0, 0, 255, 255]), "{:?}", pixel(&ed, 0.0));
    ed.apply(Command::RemoveEffect { effect_id: tint }).unwrap();
    let first = ed.project().main().tracks[0].clips[0].effects[0].id;
    ed.apply(Command::RemoveEffect { effect_id: first }).unwrap();
    effect(&mut ed, clip, "tint", &[("color", color(0.0, 0.0, 1.0))]);
    effect(&mut ed, clip, "invert", &[]);
    assert!(close(pixel(&ed, 0.0), [255, 255, 0, 255]), "{:?}", pixel(&ed, 0.0));
}

#[test]
fn params_animate_and_bad_values_fall_back() {
    let (mut ed, v) = editor();
    let clip = red(&mut ed, v, 0.0, 2.0);
    let tint = effect(&mut ed, clip, "tint", &[("color", color(0.0, 0.0, 1.0))]);
    for (time, amount) in [(0.0, 0.0), (1.0, 1.0)] {
        ed.apply(Command::SetKeyframe {
            effect_id: tint,
            param: "amount".into(),
            time: secs(time),
            value: Value::Number(amount),
            interp: Interp::Linear,
        })
        .unwrap();
    }
    // À mi-chemin, la moitié de chaque, en lumière linéaire : 188.
    assert!(close(pixel(&ed, 0.5), [188, 0, 188, 255]), "{:?}", pixel(&ed, 0.5));
    assert!(close(pixel(&ed, 1.5), [0, 0, 255, 255]));

    // Le cœur ne connaît pas les bornes (2b.6) : le rendu remplace et prévient.
    ed.apply(Command::SetParam { effect_id: tint, name: "amount".into(), value: Value::Number(7.0) }).unwrap();
    let out = render(&ed, 0.5, 1.0, &mut NoMedia);
    assert!(close(out.image.download(gpu()).unwrap().pixel(0, 0), [0, 0, 255, 255]));
    assert!(out.warnings.iter().any(|w| w.contains("amount") && w.contains("défaut")), "{:?}", out.warnings);
}

#[test]
fn unknown_effects_are_skipped_with_a_warning() {
    let (mut ed, v) = editor();
    let clip = red(&mut ed, v, 0.0, 2.0);
    effect(&mut ed, clip, "brouillard", &[]);
    effect(&mut ed, clip, "cross_dissolve", &[]);
    let out = render(&ed, 0.0, 1.0, &mut NoMedia);
    assert!(close(out.image.download(gpu()).unwrap().pixel(0, 0), [255, 0, 0, 255]));
    assert_eq!(out.warnings.len(), 2, "{:?}", out.warnings);
    assert!(out.warnings[0].contains("« brouillard » inconnu"));
    assert!(out.warnings[1].contains("est une transition"));
}

#[test]
fn adjustment_layers_change_what_is_below() {
    let (mut ed, v) = editor();
    red(&mut ed, v, 0.0, 2.0);
    let top = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let adjust = generator(&mut ed, top, Generator::Adjustment, 0.0, 1.0);
    // Sans effet, il ne fait rien.
    assert!(close(pixel(&ed, 0.5), [255, 0, 0, 255]));
    effect(&mut ed, adjust, "invert", &[]);
    assert!(close(pixel(&ed, 0.5), [0, 255, 255, 255]));
    // À moitié : moitié rouge, moitié cyan, soit un gris à 0,5 linéaire.
    ed.apply(Command::SetClipProp { clip_id: adjust, name: "opacity".into(), value: Value::Number(0.5) }).unwrap();
    assert!(close(pixel(&ed, 0.5), [188, 188, 188, 255]), "{:?}", pixel(&ed, 0.5));
    // Après sa fin, plus rien.
    assert!(close(pixel(&ed, 1.5), [255, 0, 0, 255]));
}

#[test]
fn pixel_params_follow_the_preview_scale() {
    let (mut ed, v) = editor();
    let media = ed
        .apply(Command::ImportMedia {
            path: "moities.png".into(),
            kind: MediaKind::Image,
            duration: None,
            width: Some(16),
            height: Some(8),
            fps: None,
            has_audio: Some(false),
        })
        .unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: v,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    effect(&mut ed, clip, "shift", &[("offset", Value::Point(Point { x: 4.0, y: 0.0 }))]);
    // 4 px vers la droite : la limite rouge/vert passe de x = 8 à x = 12, les
    // 4 premières colonnes sont vides.
    let row = |frame: &Frame, x: u32| frame.pixel(x, frame.height / 2)[..2].to_vec();
    let full = render(&ed, 0.0, 1.0, &mut Halves).image.download(gpu()).unwrap();
    let got: Vec<_> = [3, 4, 11, 12].map(|x| row(&full, x)).into();
    assert_eq!(got, [vec![0, 0], vec![255, 0], vec![255, 0], vec![0, 255]]);
    // En aperçu moitié, l'image est décodée en 8×4 et le décalage devient
    // 2 px : même mise en page, deux fois plus petite.
    let half = render(&ed, 0.0, 0.5, &mut Halves).image.download(gpu()).unwrap();
    let got: Vec<_> = [1, 2, 5, 6].map(|x| row(&half, x)).into();
    assert_eq!(got, [vec![0, 0], vec![255, 0], vec![255, 0], vec![0, 255]]);
}

#[test]
fn transitions_come_from_the_registry_with_their_params() {
    let (mut ed, v) = editor();
    let left = red(&mut ed, v, 0.0, 2.0);
    let right = red(&mut ed, v, 2.0, 2.0);
    ed.apply(Command::SetClipProp { clip_id: right, name: "color".into(), value: color(0.0, 0.0, 1.0) }).unwrap();
    ed.apply(Command::AddTransition {
        clip_id: left,
        kind: "fade_to".into(),
        duration: secs(1.0),
        align: CutAlign::StartAtCut,
        params: [("color".to_string(), color(0.0, 1.0, 0.0))].into(),
    })
    .unwrap();
    // Au milieu, toute la couleur choisie.
    assert!(close(pixel(&ed, 2.5), [0, 255, 0, 255]), "{:?}", pixel(&ed, 2.5));
    // Au quart : moitié rouge, moitié vert.
    assert!(close(pixel(&ed, 2.25), [188, 188, 0, 255]), "{:?}", pixel(&ed, 2.25));
    assert!(render(&ed, 2.25, 1.0, &mut NoMedia).warnings.is_empty());
}
