//! Les masques : ajoutés, réglés, animés, combinés, retirés, avec un seul
//! Ctrl+Z par commande ; les tracés s'animent sommet par sommet ; le format 3
//! les enregistre et relit les fichiers d'avant.

use kino_core::*;
use std::collections::BTreeMap;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn pt(x: f64, y: f64) -> Value {
    Value::Point(Point { x, y })
}

/// Une couleur unie de 4 s sur V1, un son sur A1.
fn editor() -> (Editor, Id, Id) {
    let mut ed = Editor::new(Project::new("Masques"));
    let v1 =
        ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: v1,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let a1 =
        ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: Some("A1".into()) }).unwrap()[0];
    (ed, clip, a1)
}

fn add(ed: &mut Editor, clip_id: Id, shape: MaskShape, props: &[(&str, Value)]) -> Result<Id, EditError> {
    let props: BTreeMap<String, Value> = props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    ed.apply(Command::AddMask { clip_id, shape, mode: MaskMode::Add, inverted: false, props }).map(|ids| ids[0])
}

fn mask(ed: &Editor, clip_id: Id, mask_id: Id) -> Mask {
    ed.project().clip(clip_id).unwrap().masks.iter().find(|m| m.id == mask_id).unwrap().clone()
}

fn diamond(size: f64) -> Value {
    Value::Path(vec![
        PathPoint::corner(0.0, -size),
        PathPoint::corner(size, 0.0),
        PathPoint::corner(0.0, size),
        PathPoint::corner(-size, 0.0),
    ])
}

#[test]
fn masks_are_added_set_and_removed_one_undo_each() {
    let (mut ed, clip, _) = editor();
    let ellipse = add(&mut ed, clip, MaskShape::Ellipse, &[("size", pt(300.0, 200.0))]).unwrap();
    let m = mask(&ed, clip, ellipse);
    assert_eq!((m.shape, m.mode, m.inverted), (MaskShape::Ellipse, MaskMode::Add, false));
    assert_eq!(m.prop("size", Time::ZERO), Some(pt(300.0, 200.0)));
    assert_eq!(m.prop("center", Time::ZERO), Some(pt(0.0, 0.0)), "défaut");
    assert_eq!(m.prop("feather", Time::ZERO), Some(Value::Number(0.0)));

    ed.apply(Command::SetMaskProp {
        clip_id: clip,
        mask_id: ellipse,
        name: "feather".into(),
        value: Value::Number(20.0),
    })
    .unwrap();
    ed.apply(Command::SetMask {
        clip_id: clip,
        mask_id: ellipse,
        mode: Some(MaskMode::Subtract),
        inverted: Some(true),
    })
    .unwrap();
    let m = mask(&ed, clip, ellipse);
    assert_eq!((m.mode, m.inverted), (MaskMode::Subtract, true));
    assert_eq!(m.prop("feather", Time::ZERO), Some(Value::Number(20.0)));

    let path = add(&mut ed, clip, MaskShape::Path, &[("path", diamond(100.0))]).unwrap();
    assert_ne!(path, ellipse);
    assert_eq!(ed.project().clip(clip).unwrap().masks.len(), 2, "dans l'ordre d'ajout");
    ed.apply(Command::RemoveMask { clip_id: clip, mask_id: ellipse }).unwrap();
    assert_eq!(ed.project().clip(clip).unwrap().masks.iter().map(|m| m.id).collect::<Vec<_>>(), vec![path]);

    // Chaque commande s'annule d'un coup : retrait, ajout du tracé, mode, contour, ajout de l'ellipse.
    assert!(ed.undo());
    assert_eq!(ed.project().clip(clip).unwrap().masks.len(), 2);
    assert!(ed.undo());
    assert_eq!(ed.project().clip(clip).unwrap().masks.len(), 1);
    assert!(ed.undo());
    assert_eq!(mask(&ed, clip, ellipse).mode, MaskMode::Add);
    assert!(ed.undo());
    assert!(ed.undo());
    assert!(ed.project().clip(clip).unwrap().masks.is_empty());
}

#[test]
fn mask_values_are_checked_with_clear_messages() {
    let (mut ed, clip, a1) = editor();
    let msg = |r: Result<Id, EditError>| r.unwrap_err().to_string();
    assert!(
        msg(add(&mut ed, clip, MaskShape::Rectangle, &[("path", diamond(10.0))])).contains("ne va pas sur ce masque")
    );
    assert!(msg(add(&mut ed, clip, MaskShape::Ellipse, &[("roundness", Value::Number(5.0))]))
        .contains("ne va pas sur ce masque"));
    assert!(msg(add(&mut ed, clip, MaskShape::Ellipse, &[("taille", pt(1.0, 1.0))])).contains("inconnue"));
    assert!(msg(add(&mut ed, clip, MaskShape::Ellipse, &[("feather", Value::Number(-1.0))])).contains("entre"));
    assert!(msg(add(&mut ed, clip, MaskShape::Ellipse, &[("opacity", Value::Number(2.0))])).contains("entre"));
    assert!(msg(add(&mut ed, clip, MaskShape::Ellipse, &[("size", Value::Number(2.0))])).contains("attend un point"));
    let two = Value::Path(vec![PathPoint::corner(0.0, 0.0), PathPoint::corner(1.0, 1.0)]);
    assert!(msg(add(&mut ed, clip, MaskShape::Path, &[("path", two)])).contains("trois sommets"));
    let nan = Value::Path(vec![PathPoint::corner(f64::NAN, 0.0); 3]);
    assert!(msg(add(&mut ed, clip, MaskShape::Path, &[("path", nan)])).contains("invalide"));

    // Sur un son : pas de masque.
    let sound = ed
        .apply(Command::AddClip {
            track_id: a1,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(1.0)),
            audio_track_id: None,
        })
        .map(|ids| ids[0]);
    if let Ok(sound) = sound {
        assert!(msg(add(&mut ed, sound, MaskShape::Ellipse, &[])).contains("piste vidéo"));
    }

    let m = add(&mut ed, clip, MaskShape::Ellipse, &[]).unwrap();
    let e = ed.apply(Command::SetMask { clip_id: clip, mask_id: m, mode: None, inverted: None }).unwrap_err();
    assert!(e.to_string().contains("rien à changer"), "{e}");
    let e = ed.apply(Command::RemoveMask { clip_id: clip, mask_id: 999 }).unwrap_err();
    assert!(e.to_string().contains("masque 999 introuvable"), "{e}");
}

#[test]
fn a_path_animates_point_by_point_with_the_same_number_of_points() {
    let (mut ed, clip, _) = editor();
    let m = add(&mut ed, clip, MaskShape::Path, &[]).unwrap();
    let key = |t: f64, value: Value| Keyframe { time: secs(t), value, interp: Interp::Linear };
    ed.apply(Command::SetMaskAnimation {
        clip_id: clip,
        mask_id: m,
        prop: "path".into(),
        keys: vec![key(0.0, diamond(100.0)), key(2.0, diamond(200.0))],
    })
    .unwrap();
    let mid = mask(&ed, clip, m).prop("path", secs(1.0)).unwrap();
    assert_eq!(mid, diamond(150.0), "à mi-chemin, chaque sommet à mi-chemin");

    // Les poignées s'interpolent aussi.
    let curved = |h: f64| {
        let mut points =
            vec![PathPoint::corner(0.0, -100.0), PathPoint::corner(100.0, 0.0), PathPoint::corner(0.0, 100.0)];
        points[0].handle_out = Point { x: h, y: 0.0 };
        Value::Path(points)
    };
    let m2 = add(&mut ed, clip, MaskShape::Path, &[]).unwrap();
    ed.apply(Command::SetMaskAnimation {
        clip_id: clip,
        mask_id: m2,
        prop: "path".into(),
        keys: vec![key(0.0, curved(0.0)), key(1.0, curved(40.0))],
    })
    .unwrap();
    assert_eq!(mask(&ed, clip, m2).prop("path", secs(0.5)).unwrap(), curved(20.0));

    let e = ed
        .apply(Command::SetMaskAnimation {
            clip_id: clip,
            mask_id: m,
            prop: "path".into(),
            keys: vec![key(0.0, diamond(100.0)), key(1.0, curved(0.0))],
        })
        .unwrap_err();
    assert!(e.to_string().contains("même nombre de sommets"), "{e}");
    let e = ed
        .apply(Command::SetMaskAnimation {
            clip_id: clip,
            mask_id: m,
            prop: "feather".into(),
            keys: vec![key(9.0, Value::Number(1.0))],
        })
        .unwrap_err();
    assert!(e.to_string().contains("entre 0 et 4"), "{e}");

    // Rogner le début du clip fait suivre les clés des masques.
    ed.apply(Command::TrimClip { clip_id: clip, start: Some(secs(1.0)), end: None }).unwrap();
    let mask = mask(&ed, clip, m);
    let Some(Param::Animated(keys)) = mask.props.get("path") else { panic!("tracé non animé") };
    assert_eq!(keys.iter().map(|k| k.time).collect::<Vec<_>>(), vec![secs(-1.0), secs(1.0)]);
}

#[test]
fn masks_and_paths_are_saved_in_format_3() {
    let (mut ed, clip, _) = editor();
    let mut curved = vec![PathPoint::corner(0.0, -50.0), PathPoint::corner(50.0, 50.0), PathPoint::corner(-50.0, 50.0)];
    curved[1].handle_in = Point { x: 10.0, y: -5.0 };
    let m = add(&mut ed, clip, MaskShape::Path, &[("path", Value::Path(curved.clone()))]).unwrap();
    ed.apply(Command::SetMask { clip_id: clip, mask_id: m, mode: Some(MaskMode::Intersect), inverted: None }).unwrap();
    ed.apply(Command::SetClipProp { clip_id: clip, name: "matte".into(), value: Value::Text("luma".into()) }).unwrap();

    let text = ed.project().to_json();
    assert!(text.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert!(text.contains("\"in\""), "les poignées s'écrivent `in` et `out`");
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, *ed.project());
    let mask = &back.clip(clip).unwrap().masks[0];
    assert_eq!((mask.shape, mask.mode), (MaskShape::Path, MaskMode::Intersect));
    assert_eq!(mask.prop("path", Time::ZERO), Some(Value::Path(curved)));

    // Un sommet sans poignées s'écrit en JSON court ; un champ inconnu est refusé.
    let short: Value = serde_json::from_str(r#"[{"x": 1, "y": 2}, {"x": 3, "y": 4}, {"x": 5, "y": 6}]"#).unwrap();
    assert_eq!(
        short,
        Value::Path(vec![PathPoint::corner(1.0, 2.0), PathPoint::corner(3.0, 4.0), PathPoint::corner(5.0, 6.0)])
    );
    assert!(serde_json::from_str::<Value>(r#"[{"x": 1, "y": 2, "z": 3}]"#).is_err());

    // La propriété `matte` n'accepte que ses valeurs.
    let e = ed
        .apply(Command::SetClipProp { clip_id: clip, name: "matte".into(), value: Value::Text("chroma".into()) })
        .unwrap_err();
    assert!(e.to_string().contains("alpha_inverted"), "{e}");
    assert_eq!(MATTES, ["none", "alpha", "alpha_inverted", "luma", "luma_inverted"]);
}
