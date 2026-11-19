//! Les interpolations nommées et `SetClipAnimation` : toute l'animation d'une
//! propriété posée d'un coup (préréglages, copier/coller d'animations).

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn number(v: Value) -> f64 {
    match v {
        Value::Number(n) => n,
        other => panic!("nombre attendu : {other:?}"),
    }
}

fn keyframe(t: f64, value: Value, interp: Interp) -> Keyframe {
    Keyframe { time: secs(t), value, interp }
}

/// Un clip de 10 s sur une piste vidéo.
fn setup() -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("animation"));
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Text),
            audio_track_id: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(10.0)),
        })
        .unwrap()[0];
    (ed, clip)
}

fn at(ed: &Editor, clip: Id, prop: &str, t: f64) -> f64 {
    number(ed.project().clip(clip).unwrap().prop(prop, secs(t)).unwrap())
}

/// L'opacité de 0 à 1 entre 0 et 1 s avec cette interpolation, lue à `x` s.
fn eased(interp: Interp, x: f64) -> f64 {
    let (mut ed, clip) = setup();
    let keys = vec![keyframe(0.0, Value::Number(0.0), interp), keyframe(1.0, Value::Number(1.0), Interp::Linear)];
    ed.apply(Command::SetClipAnimation { clip_id: clip, prop: "opacity".into(), keys }).unwrap();
    // Les instants sont alignés sur les images (30 i/s) : on lit sur une image.
    at(&ed, clip, "opacity", x)
}

#[test]
fn named_easings_have_their_shape() {
    let x = 0.5;
    assert!((eased(Interp::Linear, x) - 0.5).abs() < 1e-9);
    assert!(eased(Interp::EaseIn, x) < 0.35, "ease_in part lentement : {}", eased(Interp::EaseIn, x));
    assert!(eased(Interp::EaseOut, x) > 0.65, "ease_out arrive lentement : {}", eased(Interp::EaseOut, x));
    assert!((eased(Interp::EaseInOut, x) - 0.5).abs() < 1e-6, "symétrique");
    assert!(eased(Interp::EaseInOut, 0.2) < 0.2 && eased(Interp::EaseInOut, 0.8) > 0.8);
    // back_out dépasse l'arrivée avant d'y revenir (mais l'opacité reste bornée au rendu, pas ici).
    let peak = (1..30).map(|i| eased(Interp::BackOut, i as f64 / 30.0)).fold(0.0, f64::max);
    assert!(peak > 1.05, "dépassement {peak}");
    assert!((eased(Interp::BackOut, 1.0) - 1.0).abs() < 1e-9, "arrive à la valeur");
    // Les mêmes que les courbes de Bézier qu'elles nomment.
    let same = Interp::Bezier([0.42, 0.0, 0.58, 1.0]);
    assert!((eased(Interp::EaseInOut, 0.3) - eased(same, 0.3)).abs() < 1e-12);
}

#[test]
fn named_easings_read_and_write_json_like_agents_send_them() {
    for (name, interp) in [
        ("\"ease_in\"", Interp::EaseIn),
        ("\"ease_out\"", Interp::EaseOut),
        ("\"ease_in_out\"", Interp::EaseInOut),
        ("\"back_out\"", Interp::BackOut),
    ] {
        let parsed: Interp = serde_json::from_str(name).unwrap();
        assert_eq!(parsed, interp);
        assert_eq!(serde_json::to_string(&interp).unwrap(), name);
    }
    // Une clé sans `interp` est linéaire ; une commande complète, comme un agent l'envoie.
    let key: Keyframe = serde_json::from_str(r#"{"time": 1.5, "value": 0.5}"#).unwrap();
    assert_eq!((key.time, key.interp), (secs(1.5), Interp::Linear));
    let command: Command = serde_json::from_str(
        r#"{"type": "set_clip_animation", "clip_id": 3, "prop": "opacity",
            "keys": [{"time": 0, "value": 0, "interp": "ease_out"}, {"time": 1, "value": 1}]}"#,
    )
    .unwrap();
    assert!(matches!(command, Command::SetClipAnimation { clip_id: 3, ref keys, .. } if keys.len() == 2));
}

#[test]
fn set_clip_animation_replaces_the_whole_animation() {
    let (mut ed, clip) = setup();
    ed.apply(Command::SetClipKeyframe {
        clip_id: clip,
        prop: "opacity".into(),
        time: secs(5.0),
        value: Value::Number(0.2),
        interp: Interp::Linear,
    })
    .unwrap();
    // Dans le désordre, avec une clé hors de la grille d'images : triées et alignées.
    let keys = vec![
        keyframe(2.0, Value::Number(1.0), Interp::Linear),
        keyframe(0.0, Value::Number(0.0), Interp::EaseOut),
        keyframe(3.01, Value::Number(0.5), Interp::Hold),
    ];
    ed.apply(Command::SetClipAnimation { clip_id: clip, prop: "opacity".into(), keys }).unwrap();
    let Some(Param::Animated(stored)) = ed.project().clip(clip).unwrap().props.get("opacity").cloned() else {
        panic!("animée")
    };
    let times: Vec<Time> = stored.iter().map(|k| k.time).collect();
    let fps = ed.project().main().settings.fps;
    assert_eq!(times, vec![Time::ZERO, secs(2.0), fps.snap(secs(3.01))], "l'ancienne clé de 5 s est partie");
    assert_eq!(at(&ed, clip, "opacity", 9.0), 0.5);
    assert!(at(&ed, clip, "opacity", 1.0) > 0.5, "ease_out sur le premier segment");

    // Un seul Ctrl+Z ramène l'ancienne animation.
    assert!(ed.undo());
    assert_eq!(at(&ed, clip, "opacity", 5.0), 0.2);
}

#[test]
fn set_clip_animation_checks_every_key() {
    let (mut ed, clip) = setup();
    let set = |keys: Vec<Keyframe>, prop: &str| Command::SetClipAnimation { clip_id: clip, prop: prop.into(), keys };
    let n = |v: f64| Value::Number(v);
    let refused = [
        (set(vec![], "opacity"), "au moins une"),
        (set(vec![keyframe(0.0, n(2.0), Interp::Linear)], "opacity"), "entre"),
        (set(vec![keyframe(11.0, n(1.0), Interp::Linear)], "opacity"), "clé"),
        (set(vec![keyframe(0.0, Value::Text("a".into()), Interp::Linear)], "text"), "anime"),
        (set(vec![keyframe(0.0, n(1.0), Interp::Bezier([2.0, 0.0, 0.5, 1.0]))], "opacity"), "Bézier"),
        (set(vec![keyframe(0.0, n(1.0), Interp::Linear)], "volume"), "ne va pas"),
        (set(vec![keyframe(0.0, n(1.0), Interp::Linear)], "inconnue"), "inconnue"),
    ];
    for (command, why) in refused {
        let e = ed.apply(command).unwrap_err().to_string();
        assert!(e.contains(why), "« {e} » devrait parler de « {why} »");
    }
    assert!(ed.project().clip(clip).unwrap().props.is_empty(), "rien de posé");
}

#[test]
fn every_easing_has_the_bezier_that_draws_it() {
    // Les poignées données par `bezier()` refont exactement la même courbe.
    for interp in [Interp::Linear, Interp::Smooth, Interp::EaseIn, Interp::EaseOut, Interp::EaseInOut, Interp::BackOut]
    {
        let curve = Interp::Bezier(interp.bezier().unwrap());
        for i in 1..30 {
            let x = i as f64 / 30.0;
            let (a, b) = (eased(interp, x), eased(curve, x));
            assert!((a - b).abs() < 1e-6, "{interp:?} à {x} : {a} contre {b}");
        }
    }
    assert_eq!(Interp::Hold.bezier(), None);
}
