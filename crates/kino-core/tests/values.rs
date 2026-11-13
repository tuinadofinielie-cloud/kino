//! Valeurs typées des paramètres (nombre, booléen, texte, point, couleur),
//! images clés par type et interpolation de Bézier.

use kino_core::*;
use std::collections::BTreeMap;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Projet avec un clip de 10 s et un effet sans paramètre.
fn setup() -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("test"));
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "a.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(10.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: None,
        })
        .unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(0.0),
            source_in: None,
            duration: None,
        })
        .unwrap()[0];
    let fx = ed.apply(Command::AddEffect { clip_id: clip, kind: "test".into(), params: BTreeMap::new() }).unwrap()[0];
    (ed, fx)
}

fn key(fx: Id, param: &str, t: f64, value: Value, interp: Interp) -> Command {
    Command::SetKeyframe { effect_id: fx, param: param.into(), time: secs(t), value, interp }
}

fn sample(ed: &Editor, fx: Id, param: &str, t: f64) -> Value {
    ed.project().effect(fx).unwrap().params[param].sample(secs(t))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn values_read_from_plain_json() {
    let v = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    assert_eq!(v("3"), Value::Number(3.0));
    assert_eq!(v("2.5"), Value::Number(2.5));
    assert_eq!(v("true"), Value::Bool(true));
    assert_eq!(v("\"Titre\""), Value::Text("Titre".into()));
    assert_eq!(v(r#"{"x": 1, "y": -2.5}"#), Value::Point(Point { x: 1.0, y: -2.5 }));
    assert_eq!(v(r#"{"r": 1, "g": 0.5, "b": 0, "a": 0.25}"#), Value::Color(Color { r: 1.0, g: 0.5, b: 0.0, a: 0.25 }));
    // Sans alpha, la couleur est opaque.
    assert_eq!(v(r#"{"r": 1, "g": 0.5, "b": 0}"#), Value::Color(Color { r: 1.0, g: 0.5, b: 0.0, a: 1.0 }));
    // Ni point ni couleur : refusé plutôt que deviné.
    assert!(serde_json::from_str::<Value>(r#"{"x": 1, "y": 2, "z": 3}"#).is_err());
    assert!(serde_json::from_str::<Value>(r#"{"x": 1}"#).is_err());
    assert!(serde_json::from_str::<Value>("[1, 2]").is_err());

    // Et l'écriture redonne la même chose.
    for value in [
        Value::Number(2.5),
        Value::Bool(false),
        Value::Text("é".into()),
        Value::Point(Point { x: 1.0, y: 2.0 }),
        Value::Color(Color { r: 0.1, g: 0.2, b: 0.3, a: 0.4 }),
    ] {
        let text = serde_json::to_string(&value).unwrap();
        assert_eq!(v(&text), value, "{text}");
    }
}

#[test]
fn typed_params_are_stored_and_survive_save() {
    let (mut ed, fx) = setup();
    let values = [
        ("amount", Value::Number(0.5)),
        ("enabled", Value::Bool(true)),
        ("label", Value::Text("Bonjour".into())),
        ("center", Value::Point(Point { x: 960.0, y: 540.0 })),
        ("tint", Value::Color(Color { r: 1.0, g: 0.5, b: 0.0, a: 1.0 })),
    ];
    for (name, value) in &values {
        ed.apply(Command::SetParam { effect_id: fx, name: name.to_string(), value: value.clone() }).unwrap();
    }
    for (name, value) in &values {
        assert_eq!(&sample(&ed, fx, name, 3.0), value);
    }
    let reloaded = Project::from_json(&ed.project().to_json()).unwrap();
    assert_eq!(&reloaded, ed.project());

    // Valeurs initiales typées à la création de l'effet, comme les enverrait un agent.
    let cmd: Command = serde_json::from_str(
        r#"{"type": "add_effect", "clip_id": 4, "kind": "titre",
            "params": {"text": "Fin", "size": 72, "color": {"r": 1, "g": 1, "b": 1}, "pos": {"x": 10, "y": 20}}}"#,
    )
    .unwrap();
    let titre = ed.apply(cmd).unwrap()[0];
    assert_eq!(sample(&ed, titre, "text", 0.0), Value::Text("Fin".into()));
    assert_eq!(sample(&ed, titre, "size", 0.0), Value::Number(72.0));
    assert_eq!(sample(&ed, titre, "color", 0.0), Value::Color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }));
    assert_eq!(sample(&ed, titre, "pos", 0.0), Value::Point(Point { x: 10.0, y: 20.0 }));
}

#[test]
fn invalid_values_are_refused() {
    let (mut ed, fx) = setup();
    let before = ed.project().clone();
    let mut set = |value: Value| ed.apply(Command::SetParam { effect_id: fx, name: "p".into(), value });
    assert!(set(Value::Number(f64::NAN)).is_err());
    assert!(set(Value::Point(Point { x: f64::INFINITY, y: 0.0 })).is_err());
    assert!(set(Value::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.5 })).is_err(), "alpha hors de 0..1");
    assert!(set(Value::Color(Color { r: -0.1, g: 0.0, b: 0.0, a: 1.0 })).is_err(), "composante négative");
    // Au-dessus de 1 : autorisé (couleur plus lumineuse que le blanc de l'écran).
    assert!(set(Value::Color(Color { r: 2.0, g: 0.0, b: 0.0, a: 1.0 })).is_ok());
    ed.undo();
    assert_eq!(ed.project(), &before);
}

#[test]
fn points_and_colors_interpolate_per_component() {
    let (mut ed, fx) = setup();
    ed.apply_batch(&[
        key(fx, "pos", 0.0, Value::Point(Point { x: 0.0, y: 100.0 }), Interp::Linear),
        key(fx, "pos", 4.0, Value::Point(Point { x: 200.0, y: 0.0 }), Interp::Linear),
        key(fx, "col", 0.0, Value::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }), Interp::Linear),
        key(fx, "col", 4.0, Value::Color(Color { r: 1.0, g: 0.5, b: 0.0, a: 1.0 }), Interp::Linear),
    ])
    .unwrap();
    assert_eq!(sample(&ed, fx, "pos", 1.0), Value::Point(Point { x: 50.0, y: 75.0 }));
    assert_eq!(sample(&ed, fx, "pos", 9.0), Value::Point(Point { x: 200.0, y: 0.0 }));
    assert_eq!(sample(&ed, fx, "col", 2.0), Value::Color(Color { r: 0.5, g: 0.25, b: 0.0, a: 0.5 }));
}

#[test]
fn keyframes_keep_one_type_and_only_numeric_types_animate() {
    let (mut ed, fx) = setup();
    ed.apply(key(fx, "p", 0.0, Value::Number(1.0), Interp::Linear)).unwrap();

    let e = ed.apply(key(fx, "p", 2.0, Value::Point(Point { x: 0.0, y: 0.0 }), Interp::Linear)).unwrap_err();
    assert!(e.0.contains("nombre") && e.0.contains("point"), "{e}");

    let e = ed.apply(key(fx, "t", 0.0, Value::Text("a".into()), Interp::Hold)).unwrap_err();
    assert!(e.0.contains("texte"), "{e}");
    assert!(ed.apply(key(fx, "b", 0.0, Value::Bool(true), Interp::Hold)).is_err());

    // Un paramètre fixe peut changer de type en devenant animé, et inversement.
    ed.apply(Command::SetParam { effect_id: fx, name: "q".into(), value: Value::Text("x".into()) }).unwrap();
    ed.apply(key(fx, "q", 1.0, Value::Number(4.0), Interp::Linear)).unwrap();
    assert_eq!(sample(&ed, fx, "q", 0.0), Value::Number(4.0));
    ed.apply(Command::SetParam { effect_id: fx, name: "q".into(), value: Value::Bool(true) }).unwrap();
    assert_eq!(sample(&ed, fx, "q", 0.0), Value::Bool(true));

    // Retirer la dernière clé laisse sa valeur, fixe.
    ed.apply(Command::RemoveKeyframe { effect_id: fx, param: "p".into(), time: secs(0.0) }).unwrap();
    assert_eq!(ed.project().effect(fx).unwrap().params["p"], Param::Static(Value::Number(1.0)));
}

#[test]
fn bezier_interpolation() {
    let (mut ed, fx) = setup();
    let ramp = |ed: &mut Editor, name: &str, interp: Interp| {
        ed.apply_batch(&[
            key(fx, name, 0.0, Value::Number(0.0), interp),
            key(fx, name, 10.0, Value::Number(100.0), Interp::Linear),
        ])
        .unwrap();
    };
    let num = |ed: &Editor, name: &str, t: f64| sample(ed, fx, name, t).as_number().unwrap();

    // La diagonale est une interpolation linéaire.
    ramp(&mut ed, "lin", Interp::Bezier([0.0, 0.0, 1.0, 1.0]));
    for t in [1.0, 2.5, 5.0, 9.0] {
        assert!(close(num(&ed, "lin", t), t * 10.0), "t={t} : {}", num(&ed, "lin", t));
    }

    // « ease-in-out » de CSS : symétrique, lent aux deux bouts.
    ramp(&mut ed, "eio", Interp::Bezier([0.42, 0.0, 0.58, 1.0]));
    assert!(close(num(&ed, "eio", 5.0), 50.0));
    assert!(num(&ed, "eio", 1.0) < 5.0);
    assert!(num(&ed, "eio", 9.0) > 95.0);
    assert!(close(num(&ed, "eio", 2.0) + num(&ed, "eio", 8.0), 100.0));
    // Valeur de référence : cubic-bezier(0.42, 0, 0.58, 1) en x = 0.25 vaut 0.1291…
    assert!((num(&ed, "eio", 2.5) - 12.916).abs() < 0.01, "{}", num(&ed, "eio", 2.5));

    // Toujours croissante en temps : pas de retour en arrière.
    let mut last = -1.0;
    for frame in 0..=300 {
        let v = num(&ed, "eio", frame as f64 / 30.0);
        assert!(v >= last, "image {frame}");
        last = v;
    }

    // Les ordonnées peuvent sortir de 0..1 : dépassement (rebond).
    ramp(&mut ed, "over", Interp::Bezier([0.3, 0.0, 0.5, 1.8]));
    assert!((0..=300).any(|f| num(&ed, "over", f as f64 / 30.0) > 100.0));
    assert!(close(num(&ed, "over", 10.0), 100.0));

    // Les abscisses doivent rester dans 0..1, sinon le temps reculerait.
    for bad in [[1.2, 0.0, 0.5, 1.0], [0.2, 0.0, -0.1, 1.0], [0.2, f64::NAN, 0.5, 1.0]] {
        assert!(ed.apply(key(fx, "bad", 0.0, Value::Number(0.0), Interp::Bezier(bad))).is_err(), "{bad:?}");
    }
}

#[test]
fn interp_json_shapes() {
    let cmd: Command = serde_json::from_str(
        r#"{"type": "set_keyframe", "effect_id": 5, "param": "p", "time": 1, "value": {"x": 1, "y": 2},
            "interp": {"bezier": [0.25, 0.1, 0.25, 1]}}"#,
    )
    .unwrap();
    assert_eq!(
        cmd,
        Command::SetKeyframe {
            effect_id: 5,
            param: "p".into(),
            time: secs(1.0),
            value: Value::Point(Point { x: 1.0, y: 2.0 }),
            interp: Interp::Bezier([0.25, 0.1, 0.25, 1.0]),
        }
    );
    // Les anciennes écritures restent valables.
    assert_eq!(serde_json::from_str::<Interp>("\"smooth\"").unwrap(), Interp::Smooth);
    assert_eq!(serde_json::to_string(&Interp::Hold).unwrap(), "\"hold\"");
    assert_eq!(
        serde_json::to_string(&Interp::Bezier([0.0, 0.5, 1.0, 1.0])).unwrap(),
        r#"{"bezier":[0.0,0.5,1.0,1.0]}"#
    );
}
