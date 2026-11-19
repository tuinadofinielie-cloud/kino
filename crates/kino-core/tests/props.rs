//! Propriétés animables d'un clip : transformation, opacité, fusion, son, générateurs.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn pt(x: f64, y: f64) -> Value {
    Value::Point(Point { x, y })
}

fn add_clip(track_id: Id, media_id: Option<Id>, generator: Option<Generator>, start: f64) -> Command {
    Command::AddClip {
        track_id,
        media_id,
        source_sequence_id: None,
        generator,
        audio_track_id: None,
        start: secs(start),
        source_in: None,
        duration: None,
    }
}

fn set(clip_id: Id, name: &str, value: Value) -> Command {
    Command::SetClipProp { clip_id, name: name.into(), value }
}

fn key(clip_id: Id, prop: &str, t: f64, value: Value) -> Command {
    Command::SetClipKeyframe { clip_id, prop: prop.into(), time: secs(t), value, interp: Interp::Linear }
}

struct Setup {
    ed: Editor,
    video: Id,
    audio: Id,
    /// Clip vidéo de 10 s à 0 sur la piste vidéo.
    clip: Id,
    /// Le même média, son seul, sur la piste audio.
    sound: Id,
    media: Id,
}

fn setup() -> Setup {
    let mut ed = Editor::new(Project::new("test"));
    let video = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let audio = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "a.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(10.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let clip = ed.apply(add_clip(video, Some(media), None, 0.0)).unwrap()[0];
    let sound = ed.apply(add_clip(audio, Some(media), None, 0.0)).unwrap()[0];
    Setup { ed, video, audio, clip, sound, media }
}

fn prop(ed: &Editor, clip: Id, name: &str, t: f64) -> Value {
    ed.project().clip(clip).unwrap().prop(name, secs(t)).unwrap()
}

#[test]
fn defaults_without_storing_anything() {
    let s = setup();
    let c = s.ed.project().clip(s.clip).unwrap();
    assert!(c.props.is_empty());
    assert_eq!(c.prop("position", Time::ZERO), Some(pt(0.0, 0.0)));
    assert_eq!(c.prop("scale", Time::ZERO), Some(pt(1.0, 1.0)));
    assert_eq!(c.prop("opacity", Time::ZERO), Some(Value::Number(1.0)));
    assert_eq!(c.prop("blend_mode", Time::ZERO), Some(Value::Text("normal".into())));
    assert_eq!(c.prop("volume", Time::ZERO), Some(Value::Number(0.0)));
    assert_eq!(c.prop("nope", Time::ZERO), None);
    // Chaque propriété a une valeur par défaut acceptée par sa propre règle.
    for spec in CLIP_PROPS {
        assert!(!spec.description.is_empty());
        let _ = spec.default_value();
    }
}

#[test]
fn visual_props_are_set_animated_and_undone() {
    let mut s = setup();
    let before = s.ed.project().clone();
    s.ed.apply_batch(&[
        set(s.clip, "opacity", Value::Number(0.5)),
        set(s.clip, "blend_mode", Value::Text("screen".into())),
        set(s.clip, "anchor", pt(-10.0, 4.0)),
        key(s.clip, "position", 0.0, pt(0.0, 0.0)),
        key(s.clip, "position", 4.0, pt(400.0, -200.0)),
        key(s.clip, "rotation", 0.0, Value::Number(0.0)),
        Command::SetClipKeyframe {
            clip_id: s.clip,
            prop: "rotation".into(),
            time: secs(2.0),
            value: Value::Number(90.0),
            interp: Interp::Bezier([0.42, 0.0, 0.58, 1.0]),
        },
        key(s.clip, "rotation", 4.0, Value::Number(180.0)),
    ])
    .unwrap();
    assert_eq!(prop(&s.ed, s.clip, "opacity", 3.0), Value::Number(0.5));
    assert_eq!(prop(&s.ed, s.clip, "position", 1.0), pt(100.0, -50.0));
    assert_eq!(prop(&s.ed, s.clip, "position", 8.0), pt(400.0, -200.0));
    let rot = prop(&s.ed, s.clip, "rotation", 3.0).as_number().unwrap();
    assert!((rot - 135.0).abs() < 1e-9, "bézier symétrique, mi-chemin : {rot}");

    // Enregistré et relu à l'identique.
    assert_eq!(&Project::from_json(&s.ed.project().to_json()).unwrap(), s.ed.project());

    // Retirer les clés une à une : la dernière laisse sa valeur, fixe.
    for t in [0.0, 4.0] {
        s.ed.apply(Command::RemoveClipKeyframe { clip_id: s.clip, prop: "position".into(), time: secs(t) }).unwrap();
    }
    assert_eq!(s.ed.project().clip(s.clip).unwrap().props["position"], Param::Static(pt(400.0, -200.0)));
    assert!(s
        .ed
        .apply(Command::RemoveClipKeyframe { clip_id: s.clip, prop: "opacity".into(), time: secs(0.0) })
        .is_err());

    // Un lot = une seule étape d'annulation.
    s.ed.undo();
    s.ed.undo();
    s.ed.undo();
    assert_eq!(s.ed.project(), &before);
}

#[test]
fn values_are_checked_against_the_property() {
    let mut s = setup();
    let before = s.ed.project().clone();
    let mut refuse = |cmd: Command, words: &[&str]| {
        let e = s.ed.apply(cmd).unwrap_err();
        for w in words {
            assert!(e.0.contains(w), "« {w} » absent de : {e}");
        }
    };
    refuse(set(s.clip, "opacity", Value::Number(1.5)), &["opacity", "entre 0 et 1"]);
    refuse(set(s.clip, "opacity", pt(1.0, 1.0)), &["nombre", "point"]);
    refuse(set(s.clip, "position", Value::Number(3.0)), &["point"]);
    refuse(set(s.clip, "blend_mode", Value::Text("glow".into())), &["glow", "multiply"]);
    refuse(key(s.clip, "blend_mode", 0.0, Value::Text("add".into())), &["ne s'anime pas"]);
    refuse(set(s.clip, "rotation", Value::Number(f64::NAN)), &["invalide"]);
    refuse(set(s.clip, "wobble", Value::Number(1.0)), &["inconnue", "opacity"]);
    refuse(key(s.clip, "opacity", 11.0, Value::Number(0.0)), &["entre 0 et 10"]);
    // Le son n'a rien à faire sur une piste vidéo, ni l'image sur une piste audio.
    refuse(set(s.clip, "volume", Value::Number(-6.0)), &["ne va pas", "position"]);
    refuse(set(s.sound, "opacity", Value::Number(0.5)), &["ne va pas", "volume", "pan"]);
    // Réglages de générateur : seulement sur le bon générateur.
    refuse(set(s.clip, "color", Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })), &["ne va pas"]);
    assert_eq!(s.ed.project(), &before);
}

#[test]
fn audio_props() {
    let mut s = setup();
    s.ed.apply_batch(&[
        key(s.sound, "volume", 0.0, Value::Number(-96.0)),
        key(s.sound, "volume", 2.0, Value::Number(0.0)),
        set(s.sound, "pan", Value::Number(-0.5)),
    ])
    .unwrap();
    assert_eq!(prop(&s.ed, s.sound, "volume", 1.0), Value::Number(-48.0));
    assert_eq!(prop(&s.ed, s.sound, "pan", 5.0), Value::Number(-0.5));
    assert!(s.ed.apply(set(s.sound, "pan", Value::Number(1.2))).is_err());
    assert!(s.ed.apply(set(s.sound, "volume", Value::Number(30.0))).is_err());
}

#[test]
fn generator_settings() {
    let mut s = setup();
    let title = s.ed.apply(add_clip(s.video, None, Some(Generator::Text), 20.0)).unwrap()[0];
    let solid = s.ed.apply(add_clip(s.video, None, Some(Generator::Solid), 30.0)).unwrap()[0];
    let red = Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
    s.ed.apply_batch(&[
        set(title, "text", Value::Text("Fin".into())),
        set(title, "font_size", Value::Number(96.0)),
        set(title, "color", red.clone()),
        set(title, "opacity", Value::Number(0.8)),
        set(solid, "color", red.clone()),
    ])
    .unwrap();
    assert_eq!(prop(&s.ed, title, "text", 0.0), Value::Text("Fin".into()));
    assert_eq!(prop(&s.ed, solid, "color", 0.0), red);
    assert!(s.ed.apply(set(solid, "text", Value::Text("x".into()))).is_err(), "une couleur unie n'a pas de texte");
    assert!(s.ed.apply(set(title, "font_size", Value::Number(0.0))).is_err());
    assert!(s.ed.apply(key(title, "text", 0.0, Value::Text("a".into()))).is_err());
}

#[test]
fn text_style_props() {
    let mut s = setup();
    let title = s.ed.apply(add_clip(s.video, None, Some(Generator::Text), 20.0)).unwrap()[0];
    // Les défauts : police du système, 400, droit, centré, interligne 1,2, tout affiché, sans contour.
    assert_eq!(prop(&s.ed, title, "font", 0.0), Value::Text(String::new()));
    assert_eq!(prop(&s.ed, title, "weight", 0.0), Value::Number(400.0));
    assert_eq!(prop(&s.ed, title, "style", 0.0), Value::Text("normal".into()));
    assert_eq!(prop(&s.ed, title, "align", 0.0), Value::Text("center".into()));
    assert_eq!(prop(&s.ed, title, "line_height", 0.0), Value::Number(1.2));
    assert_eq!(prop(&s.ed, title, "reveal", 0.0), Value::Number(1.0));
    assert_eq!(prop(&s.ed, title, "outline_width", 0.0), Value::Number(0.0));

    s.ed.apply_batch(&[
        set(title, "font", Value::Text("Arial".into())),
        set(title, "weight", Value::Number(700.0)),
        set(title, "style", Value::Text("italic".into())),
        set(title, "align", Value::Text("left".into())),
        set(title, "letter_spacing", Value::Number(-3.0)),
        key(title, "reveal", 0.0, Value::Number(0.0)),
        key(title, "reveal", 2.0, Value::Number(1.0)),
        set(title, "outline_color", Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })),
    ])
    .unwrap();
    assert_eq!(prop(&s.ed, title, "reveal", 1.0), Value::Number(0.5), "la machine à écrire s'anime");
    assert_eq!(prop(&s.ed, title, "style", 0.0), Value::Text("italic".into()));

    let refused = [
        ("weight", Value::Number(50.0)),
        ("weight", Value::Number(1000.0)),
        ("style", Value::Text("gras".into())),
        ("align", Value::Text("justify".into())),
        ("line_height", Value::Number(0.0)),
        ("reveal", Value::Number(1.5)),
        ("outline_width", Value::Number(-1.0)),
        ("font", Value::Number(3.0)),
    ];
    for (name, value) in refused {
        assert!(s.ed.apply(set(title, name, value.clone())).is_err(), "{name} = {value:?} devrait être refusé");
    }
    // La police et le style ne s'animent pas ; et un texte ne va pas sur une couleur unie.
    assert!(s.ed.apply(key(title, "font", 0.0, Value::Text("Arial".into()))).is_err());
    let solid = s.ed.apply(add_clip(s.video, None, Some(Generator::Solid), 30.0)).unwrap()[0];
    assert!(s.ed.apply(set(solid, "outline_width", Value::Number(2.0))).is_err());
}

#[test]
fn keyframes_follow_trim_and_split() {
    let mut s = setup();
    s.ed.apply_batch(&[
        key(s.clip, "opacity", 2.0, Value::Number(0.0)),
        key(s.clip, "opacity", 6.0, Value::Number(1.0)),
    ])
    .unwrap();
    // Rogner à gauche de 1 s : les clés restent sur le même contenu.
    s.ed.apply(Command::TrimClip { clip_id: s.clip, start: Some(secs(1.0)), end: None }).unwrap();
    assert_eq!(prop(&s.ed, s.clip, "opacity", 3.0), Value::Number(0.5));
    // Couper à 5 s (timeline), aux trois quarts de l'animation.
    let right = s.ed.apply(Command::SplitClip { clip_id: s.clip, at: secs(5.0) }).unwrap()[0];
    assert_eq!(prop(&s.ed, right, "opacity", 0.0), Value::Number(0.75));
    assert_eq!(prop(&s.ed, right, "opacity", 2.0), Value::Number(1.0));
    assert_eq!(prop(&s.ed, s.clip, "opacity", 1.0), Value::Number(0.0));
}

#[test]
fn moving_to_another_track_kind_keeps_props_consistent() {
    let mut s = setup();
    // Un clip vidéo sans propriété peut passer sur une piste audio (il a du son)…
    s.ed.apply(Command::RemoveClip { clip_id: s.sound }).unwrap();
    s.ed.apply(Command::MoveClip { clip_id: s.clip, track_id: Some(s.audio), start: secs(0.0) }).unwrap();
    s.ed.apply(Command::MoveClip { clip_id: s.clip, track_id: Some(s.video), start: secs(0.0) }).unwrap();
    // …mais pas avec une propriété d'image.
    s.ed.apply(set(s.clip, "opacity", Value::Number(0.5))).unwrap();
    let e = s.ed.apply(Command::MoveClip { clip_id: s.clip, track_id: Some(s.audio), start: secs(0.0) }).unwrap_err();
    assert!(e.0.contains("opacity"), "{e}");
    let _ = s.media;
}

#[test]
fn json_shapes_for_agents() {
    let s = setup();
    let cmd: Command = serde_json::from_str(&format!(
        r#"{{"type": "set_clip_keyframe", "clip_id": {}, "prop": "scale", "time": 1.5, "value": {{"x": 2, "y": 2}}, "interp": "smooth"}}"#,
        s.clip
    ))
    .unwrap();
    assert!(matches!(cmd, Command::SetClipKeyframe { interp: Interp::Smooth, .. }));
    let cmd: Command =
        serde_json::from_str(r#"{"type": "set_clip_prop", "clip_id": 1, "name": "blend_mode", "value": "add"}"#)
            .unwrap();
    assert!(matches!(cmd, Command::SetClipProp { .. }));
    // Un fichier sans `props` (toutes les versions précédentes) s'ouvre : vérifié par tests/format.rs.
}

#[test]
fn prop_specs_tell_the_inspector_their_bounds_and_choices() {
    let spec = |name| PropSpec::find(name).unwrap();
    assert_eq!(spec("opacity").range(), Some((0.0, 1.0)));
    assert_eq!(spec("volume").range(), Some((-96.0, 24.0)));
    assert_eq!(spec("font_size").range(), Some((0.0, f64::INFINITY)));
    assert_eq!(spec("rotation").range(), None);
    assert_eq!(spec("blend_mode").choices(), BLEND_MODES);
    assert!(spec("opacity").choices().is_empty());
    assert!(spec("position").animatable() && spec("color").animatable() && spec("volume").animatable());
    assert!(!spec("blend_mode").animatable() && !spec("text").animatable());
}

#[test]
fn motion_blur_is_a_shutter_angle_on_video_clips() {
    let mut s = setup();
    assert_eq!(prop(&s.ed, s.clip, "motion_blur", 0.0), Value::Number(0.0), "aucun flou par défaut");
    s.ed.apply(set(s.clip, "motion_blur", Value::Number(180.0))).unwrap();
    assert_eq!(prop(&s.ed, s.clip, "motion_blur", 0.0), Value::Number(180.0));
    // S'anime, comme toute propriété numérique.
    s.ed.apply(key(s.clip, "motion_blur", 1.0, Value::Number(360.0))).unwrap();
    let e = s.ed.apply(set(s.clip, "motion_blur", Value::Number(800.0))).unwrap_err();
    assert!(e.to_string().contains("entre 0 et 720"), "{e}");
    let e = s.ed.apply(set(s.sound, "motion_blur", Value::Number(180.0))).unwrap_err();
    assert!(e.to_string().contains("ne va pas sur ce clip"), "{e}");
}
