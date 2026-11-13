//! Transitions sur la coupe entre deux clips bord à bord.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn clip_cmd(track_id: Id, media_id: Option<Id>, start: f64, source_in: f64, duration: f64) -> Command {
    Command::AddClip {
        track_id,
        media_id,
        source_sequence_id: None,
        generator: if media_id.is_none() { Some(Generator::Solid) } else { None },
        start: secs(start),
        source_in: Some(secs(source_in)),
        duration: Some(secs(duration)),
        audio_track_id: None,
    }
}

fn transition(clip_id: Id, duration: f64, align: CutAlign) -> Command {
    Command::AddTransition {
        clip_id,
        kind: "cross_dissolve".into(),
        duration: secs(duration),
        align,
        params: Default::default(),
    }
}

/// Piste vidéo, média de 10 s ; A = source 0..4 posé à 0, B = source 5..9 posé à 4.
/// Renvoie (éditeur, piste, média, A, B).
fn setup() -> (Editor, Id, Id, Id, Id) {
    let mut ed = Editor::new(Project::new("transitions"));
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
    let a = ed.apply(clip_cmd(track, Some(media), 0.0, 0.0, 4.0)).unwrap()[0];
    let b = ed.apply(clip_cmd(track, Some(media), 4.0, 5.0, 4.0)).unwrap()[0];
    (ed, track, media, a, b)
}

fn count(ed: &Editor) -> usize {
    ed.project().sequences.iter().flat_map(|s| &s.tracks).map(|t| t.transitions.len()).sum()
}

#[test]
fn a_transition_sits_on_the_cut() {
    let (mut ed, _, _, a, b) = setup();
    let id = ed.apply(transition(a, 1.0, CutAlign::Center)).unwrap()[0];
    let t = ed.project().transition(id).unwrap().clone();
    assert_eq!((t.left, t.right, t.kind.as_str()), (a, b, "cross_dissolve"));
    assert_eq!((t.before(), t.after()), (secs(0.5), secs(0.5)));
    // Sans `align` en JSON : à cheval sur la coupe.
    let cmd: Command = serde_json::from_str(
        r#"{"type": "add_transition", "clip_id": 3, "kind": "wipe", "duration": 0.5, "params": {"angle": 45}}"#,
    )
    .unwrap();
    assert!(matches!(cmd, Command::AddTransition { align: CutAlign::Center, .. }));
    let cmd: Command = serde_json::from_str(
        r#"{"type": "add_transition", "clip_id": 3, "kind": "wipe", "duration": 1, "align": "end_at_cut"}"#,
    )
    .unwrap();
    assert!(matches!(cmd, Command::AddTransition { align: CutAlign::EndAtCut, .. }));
}

#[test]
fn the_sources_must_reach_past_the_cut() {
    let (mut ed, track, media, _, b) = setup();
    // C commence au début du média : rien avant son début.
    let c = ed.apply(clip_cmd(track, Some(media), 8.0, 0.0, 2.0)).unwrap()[0];
    let e = ed.apply(transition(b, 1.0, CutAlign::Center)).unwrap_err();
    assert!(e.0.contains(&format!("clip {c}")) && e.0.contains("avant son début"), "{e}");
    assert!(ed.apply(transition(b, 1.0, CutAlign::EndAtCut)).is_err());
    // Après la coupe, seul B se prolonge : sa source va jusqu'à 10 s, il en reste 1.
    ed.apply(transition(b, 1.0, CutAlign::StartAtCut)).unwrap();

    // X finit avec son média : rien après sa fin.
    let t2 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let x = ed.apply(clip_cmd(t2, Some(media), 0.0, 6.0, 4.0)).unwrap()[0];
    ed.apply(clip_cmd(t2, Some(media), 4.0, 2.0, 4.0)).unwrap();
    let e = ed.apply(transition(x, 1.0, CutAlign::Center)).unwrap_err();
    assert!(e.0.contains("après sa fin"), "{e}");
    ed.apply(transition(x, 1.0, CutAlign::EndAtCut)).unwrap();
}

#[test]
fn refusals() {
    let (mut ed, track, media, a, b) = setup();
    let gap = ed.apply(clip_cmd(track, Some(media), 9.0, 0.0, 1.0)).unwrap()[0];
    let e = ed.apply(transition(b, 0.5, CutAlign::Center)).unwrap_err();
    assert!(e.0.contains("bord à bord"), "{e}");
    assert!(ed.apply(transition(gap, 0.5, CutAlign::Center)).is_err());
    assert!(ed.apply(transition(a, 0.0, CutAlign::Center)).is_err());
    let empty = Command::AddTransition {
        clip_id: a,
        kind: " ".into(),
        duration: secs(1.0),
        align: CutAlign::Center,
        params: Default::default(),
    };
    assert!(ed.apply(empty).is_err());
    // Plus longue que les clips : 10 s à cheval demandent 5 s dans A, qui n'en a que 4.
    let e = ed.apply(transition(a, 10.0, CutAlign::Center)).unwrap_err();
    assert!(e.0.contains("trop court"), "{e}");

    let id = ed.apply(transition(a, 1.0, CutAlign::Center)).unwrap()[0];
    let e = ed.apply(transition(a, 0.5, CutAlign::Center)).unwrap_err();
    assert!(e.0.contains(&format!("transition {id}")), "{e}");

    ed.apply(Command::SetTrackFlags { track_id: track, muted: None, locked: Some(true) }).unwrap();
    assert!(ed.apply(Command::RemoveTransition { transition_id: id }).unwrap_err().0.contains("verrouillée"));
    ed.apply(Command::SetTrackFlags { track_id: track, muted: None, locked: Some(false) }).unwrap();
    ed.apply(Command::RemoveTransition { transition_id: id }).unwrap();
    assert!(ed.apply(Command::RemoveTransition { transition_id: id }).is_err());
}

#[test]
fn it_goes_away_when_the_clips_part() {
    let (mut ed, _, _, a, b) = setup();
    ed.apply(transition(a, 1.0, CutAlign::Center)).unwrap();
    ed.apply(Command::MoveClip { clip_id: b, track_id: None, start: secs(5.0) }).unwrap();
    assert_eq!(count(&ed), 0);
    ed.undo();
    assert_eq!(count(&ed), 1);
    ed.apply(Command::TrimClip { clip_id: a, start: None, end: Some(secs(3.0)) }).unwrap();
    assert_eq!(count(&ed), 0);
    ed.undo();
    ed.apply(Command::RemoveClip { clip_id: a }).unwrap();
    assert_eq!(count(&ed), 0);
}

#[test]
fn splitting_keeps_the_transition_on_its_cut() {
    let (mut ed, _, _, a, b) = setup();
    let id = ed.apply(transition(a, 1.0, CutAlign::Center)).unwrap()[0];
    let right = ed.apply(Command::SplitClip { clip_id: a, at: secs(2.0) }).unwrap()[0];
    assert_eq!(ed.project().transition(id).unwrap().left, right);
    ed.apply(Command::SplitClip { clip_id: b, at: secs(6.0) }).unwrap();
    assert_eq!(ed.project().transition(id).unwrap().right, b);
    // Couper dans la transition laisserait un morceau trop court pour elle.
    let e = ed.apply(Command::SplitClip { clip_id: b, at: secs(4.2) }).unwrap_err();
    assert!(e.0.contains("trop court"), "{e}");
}

#[test]
fn both_edges_of_a_clip_share_its_length() {
    // Des générateurs : pas de poignées à vérifier, seulement la place.
    let mut ed = Editor::new(Project::new("place"));
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let p = ed.apply(clip_cmd(track, None, 0.0, 0.0, 1.0)).unwrap()[0];
    let q = ed.apply(clip_cmd(track, None, 1.0, 0.0, 1.0)).unwrap()[0];
    ed.apply(clip_cmd(track, None, 2.0, 0.0, 1.0)).unwrap();
    ed.apply(transition(p, 1.0, CutAlign::Center)).unwrap();
    // Q donne déjà 0,5 s à la première ; la seconde en demanderait 0,7.
    let e = ed.apply(transition(q, 1.4, CutAlign::Center)).unwrap_err();
    assert!(e.0.contains(&format!("clip {q}")), "{e}");
    ed.apply(transition(q, 1.0, CutAlign::Center)).unwrap();
}

#[test]
fn an_edit_that_breaks_a_transition_is_refused() {
    let (mut ed, _, _, a, _) = setup();
    ed.apply(transition(a, 1.0, CutAlign::Center)).unwrap();
    // Deux fois plus vite sur la même durée : A lit 0..8, il reste de quoi faire la transition.
    let fast = |r| Command::SetClipSpeed { clip_id: a, speed: Speed::from_ratio(r), keep_duration: true };
    ed.apply(fast(2.0)).unwrap();
    // 2,4 fois : A lit 0..9,6 et la transition demanderait 1,2 s de plus.
    let e = ed.apply(fast(2.4)).unwrap_err();
    assert!(e.0.contains("après sa fin"), "{e}");
    // À l'envers, la fin de A montre le début du média : rien au-delà.
    let e = ed.apply(fast(-1.0)).unwrap_err();
    assert!(e.0.contains("après sa fin"), "{e}");
}

#[test]
fn transitions_in_files() {
    let (mut ed, _, _, a, _) = setup();
    ed.apply(transition(a, 1.0, CutAlign::StartAtCut)).unwrap();
    let text = ed.project().to_json();
    assert!(text.contains("\"align\": \"start_at_cut\""), "{text}");
    assert_eq!(&Project::from_json(&text).unwrap(), ed.project());
    // Fichier d'avant les transitions.
    let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    doc["sequences"][0]["tracks"][0].as_object_mut().unwrap().remove("transitions");
    let p = Project::from_json(&doc.to_string()).unwrap();
    assert!(p.main().tracks[0].transitions.is_empty());
}
