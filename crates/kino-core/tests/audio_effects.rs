//! Les effets audio dans le modèle : la chaîne d'un clip d'une piste audio
//! (le nom et les bornes sont vérifiés par `kino-agent` et traités par
//! `kino-render`) ; elle suit le clip quand il est coupé, copié, annulé.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn setup() -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("son"));
    let media = ed
        .apply(Command::ImportMedia {
            path: "voix.wav".into(),
            kind: MediaKind::Audio,
            duration: Some(secs(4.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    (ed, clip)
}

fn add(ed: &mut Editor, clip_id: Id, kind: &str, params: &[(&str, f64)]) -> Id {
    let params = params.iter().map(|(k, v)| (k.to_string(), Value::Number(*v))).collect();
    ed.apply(Command::AddEffect { clip_id, kind: kind.into(), params }).unwrap()[0]
}

#[test]
fn a_sound_clip_keeps_its_chain_in_order_and_undo_removes_it() {
    let (mut ed, clip) = setup();
    add(&mut ed, clip, "equalizer", &[("low_gain", -6.0)]);
    let comp = add(&mut ed, clip, "compressor", &[("ratio", 4.0)]);
    let kinds: Vec<_> = ed.project().clip(clip).unwrap().effects.iter().map(|e| e.kind.clone()).collect();
    assert_eq!(kinds, ["equalizer", "compressor"]);
    // Un paramètre s'anime comme celui d'un effet vidéo.
    for (t, v) in [(0.0, 2.0), (2.0, 8.0)] {
        ed.apply(Command::SetKeyframe {
            effect_id: comp,
            param: "ratio".into(),
            time: secs(t),
            value: Value::Number(v),
            interp: Interp::Linear,
        })
        .unwrap();
    }
    assert_eq!(ed.project().effect(comp).unwrap().params["ratio"].sample(secs(1.0)), Value::Number(5.0));
    assert!(ed.undo());
    assert!(ed.undo());
    assert!(ed.undo());
    assert_eq!(ed.project().clip(clip).unwrap().effects.len(), 1);
}

#[test]
fn a_split_copies_the_chain_with_new_ids() {
    let (mut ed, clip) = setup();
    let fx = add(&mut ed, clip, "gain", &[("gain", -3.0)]);
    let right = ed.apply(Command::SplitClip { clip_id: clip, at: secs(2.0) }).unwrap()[0];
    let (l, r) = (ed.project().clip(clip).unwrap(), ed.project().clip(right).unwrap());
    assert_eq!(l.effects[0].id, fx);
    assert_eq!(r.effects[0].kind, "gain");
    assert_ne!(r.effects[0].id, fx);
    assert_eq!(r.effects[0].params["gain"], Param::Static(Value::Number(-3.0)));
    // Le fichier garde la chaîne.
    let json = serde_json::to_string(ed.project()).unwrap();
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(back.clip(right).unwrap().effects, r.effects);
}
