//! Repères de séquence et de clip.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn marker(sequence_id: Option<Id>, clip_id: Option<Id>, time: f64, name: &str) -> Command {
    Command::AddMarker {
        sequence_id,
        clip_id,
        time: secs(time),
        duration: Time::ZERO,
        name: name.into(),
        note: String::new(),
        color: MarkerColor::default(),
    }
}

/// Piste vidéo, média de 20 s, un clip de 10 s posé à 5 s. Renvoie (éditeur, piste, clip).
fn setup() -> (Editor, Id, Id) {
    let mut ed = Editor::new(Project::new("repères"));
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "a.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(20.0)),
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
            start: secs(5.0),
            source_in: None,
            duration: Some(secs(10.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    (ed, track, clip)
}

fn clip_markers(ed: &Editor, id: Id) -> Vec<(f64, String)> {
    ed.project().clip(id).unwrap().markers.iter().map(|m| (m.time.as_secs(), m.name.clone())).collect()
}

#[test]
fn sequence_markers_are_sorted_and_on_the_grid() {
    let (mut ed, _, _) = setup();
    ed.apply(marker(None, None, 30.0, "fin")).unwrap();
    let id = ed.apply(marker(None, None, 1.01, "début")).unwrap()[0];
    let names: Vec<_> = ed.project().main().markers.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["début", "fin"]);
    // 1,01 s tombe sur l'image la plus proche à 30 i/s : 1 s.
    assert_eq!(ed.project().marker(id).unwrap().time, secs(1.0));

    let other = ed
        .apply(Command::AddSequence { name: None, width: None, height: None, fps: None, sample_rate: None })
        .unwrap()[0];
    ed.apply(marker(Some(other), None, 2.0, "ailleurs")).unwrap();
    assert_eq!(ed.project().sequence(other).unwrap().markers.len(), 1);

    assert!(ed.apply(marker(None, None, -1.0, "")).is_err());
    assert!(ed.apply(marker(Some(999), None, 1.0, "")).is_err());
    let range = Command::AddMarker {
        sequence_id: None,
        clip_id: None,
        time: secs(1.0),
        duration: secs(-2.0),
        name: String::new(),
        note: String::new(),
        color: MarkerColor::Red,
    };
    assert!(ed.apply(range).is_err());
}

#[test]
fn clip_markers_live_inside_the_clip() {
    let (mut ed, _, clip) = setup();
    ed.apply(marker(None, Some(clip), 3.0, "rire")).unwrap();
    assert_eq!(clip_markers(&ed, clip), [(3.0, "rire".to_string())]);
    let e = ed.apply(marker(None, Some(clip), 11.0, "")).unwrap_err();
    assert!(e.0.contains("tenir dans le clip"), "{e}");
    let long = Command::AddMarker {
        sequence_id: None,
        clip_id: Some(clip),
        time: secs(8.0),
        duration: secs(3.0),
        name: String::new(),
        note: String::new(),
        color: MarkerColor::Green,
    };
    assert!(ed.apply(long).is_err());
    let seq = ed.project().main().id;
    let e = ed.apply(marker(Some(seq), Some(clip), 1.0, "")).unwrap_err();
    assert!(e.0.contains("pas les deux"), "{e}");
}

#[test]
fn clip_markers_follow_the_content() {
    let (mut ed, _, clip) = setup();
    ed.apply(marker(None, Some(clip), 3.0, "a")).unwrap();
    ed.apply(marker(None, Some(clip), 7.0, "b")).unwrap();
    // Rogner à gauche d'une seconde : les repères reculent d'autant, comme le contenu.
    ed.apply(Command::TrimClip { clip_id: clip, start: Some(secs(6.0)), end: None }).unwrap();
    assert_eq!(clip_markers(&ed, clip), [(2.0, "a".to_string()), (6.0, "b".to_string())]);
    // Couper entre les deux : chaque moitié garde le sien.
    let right = ed.apply(Command::SplitClip { clip_id: clip, at: secs(10.0) }).unwrap()[0];
    assert_eq!(clip_markers(&ed, clip), [(2.0, "a".to_string())]);
    assert_eq!(clip_markers(&ed, right), [(2.0, "b".to_string())]);
    let (l, r) = (&ed.project().clip(clip).unwrap().markers[0], &ed.project().clip(right).unwrap().markers[0]);
    assert_ne!(l.id, r.id);
    assert_eq!(ed.project().marker(r.id).unwrap().name, "b");
}

#[test]
fn removing_markers() {
    let (mut ed, track, clip) = setup();
    let on_seq = ed.apply(marker(None, None, 1.0, "")).unwrap()[0];
    let on_clip = ed.apply(marker(None, Some(clip), 1.0, "")).unwrap()[0];
    ed.apply(Command::SetTrackFlags { track_id: track, muted: None, locked: Some(true) }).unwrap();
    assert!(ed.apply(Command::RemoveMarker { marker_id: on_clip }).unwrap_err().0.contains("verrouillée"));
    // Les repères de séquence ne dépendent d'aucune piste.
    ed.apply(Command::RemoveMarker { marker_id: on_seq }).unwrap();
    ed.apply(Command::SetTrackFlags { track_id: track, muted: None, locked: Some(false) }).unwrap();
    ed.apply(Command::RemoveMarker { marker_id: on_clip }).unwrap();
    assert!(ed.apply(Command::RemoveMarker { marker_id: on_clip }).is_err());
    // Un repère de clip part avec son clip.
    let again = ed.apply(marker(None, Some(clip), 1.0, "")).unwrap()[0];
    ed.apply(Command::RemoveClip { clip_id: clip }).unwrap();
    assert!(ed.project().marker(again).is_none());
}

#[test]
fn markers_in_files_and_commands() {
    let (mut ed, _, clip) = setup();
    ed.apply(marker(None, None, 2.0, "chapitre 1")).unwrap();
    ed.apply(marker(None, Some(clip), 2.0, "à revoir")).unwrap();
    let text = ed.project().to_json();
    assert_eq!(&Project::from_json(&text).unwrap(), ed.project());
    let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    doc["sequences"][0].as_object_mut().unwrap().remove("markers");
    doc["sequences"][0]["tracks"][0]["clips"][0].as_object_mut().unwrap().remove("markers");
    let p = Project::from_json(&doc.to_string()).unwrap();
    assert!(p.main().markers.is_empty() && p.clip(clip).unwrap().markers.is_empty());

    let cmd: Command =
        serde_json::from_str(r#"{"type": "add_marker", "time": 12.5, "name": "chapitre 2", "color": "orange"}"#)
            .unwrap();
    let Command::AddMarker { color, duration, sequence_id, .. } = cmd else { panic!() };
    assert_eq!((color, duration, sequence_id), (MarkerColor::Orange, Time::ZERO, None));
}
