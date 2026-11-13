//! Source d'un clip : un média, une autre séquence (précomposition) ou un générateur.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn track(ed: &mut Editor, sequence_id: Option<Id>, kind: TrackKind) -> Id {
    ed.apply(Command::AddTrack { sequence_id, kind, name: None }).unwrap()[0]
}

fn sequence(ed: &mut Editor) -> Id {
    ed.apply(Command::AddSequence { name: None, width: None, height: None, fps: None, sample_rate: None }).unwrap()[0]
}

fn clip(track_id: Id, start: f64) -> Command {
    Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id: None,
        generator: None,
        audio_track_id: None,
        start: secs(start),
        source_in: None,
        duration: None,
    }
}

fn media_clip(track_id: Id, media: Id, start: f64) -> Command {
    let Command::AddClip { track_id, start, source_in, duration, .. } = clip(track_id, start) else { unreachable!() };
    Command::AddClip {
        track_id,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        audio_track_id: None,
        start,
        source_in,
        duration,
    }
}

fn seq_clip(track_id: Id, seq: Id, start: f64) -> Command {
    let Command::AddClip { track_id, start, source_in, duration, .. } = clip(track_id, start) else { unreachable!() };
    Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id: Some(seq),
        generator: None,
        audio_track_id: None,
        start,
        source_in,
        duration,
    }
}

fn gen_clip(track_id: Id, generator: Generator, start: f64) -> Command {
    let Command::AddClip { track_id, start, source_in, duration, .. } = clip(track_id, start) else { unreachable!() };
    Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id: None,
        generator: Some(generator),
        audio_track_id: None,
        start,
        source_in,
        duration,
    }
}

/// Projet : piste vidéo dans la séquence principale, et une seconde séquence
/// « intro » contenant un clip de 4 s. Renvoie (éditeur, piste principale, intro, média).
fn setup() -> (Editor, Id, Id, Id) {
    let mut ed = Editor::new(Project::new("test"));
    let v1 = track(&mut ed, None, TrackKind::Video);
    let media = ed
        .apply(Command::ImportMedia {
            path: "a.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(4.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: None,
        })
        .unwrap()[0];
    let intro = sequence(&mut ed);
    let intro_v = track(&mut ed, Some(intro), TrackKind::Video);
    ed.apply(media_clip(intro_v, media, 0.0)).unwrap();
    (ed, v1, intro, media)
}

#[test]
fn exactly_one_source_is_required() {
    let (mut ed, v1, intro, media) = setup();
    let e = ed.apply(clip(v1, 0.0)).unwrap_err();
    assert!(e.0.contains("media_id") && e.0.contains("generator"), "{e}");
    let both = Command::AddClip {
        track_id: v1,
        media_id: Some(media),
        source_sequence_id: Some(intro),
        generator: None,
        audio_track_id: None,
        start: secs(0.0),
        source_in: None,
        duration: None,
    };
    assert!(ed.apply(both).is_err());
    // L'écriture de la v0.1 marche toujours.
    let old: Command =
        serde_json::from_str(&format!(r#"{{"type": "add_clip", "track_id": {v1}, "media_id": {media}, "start": 0}}"#))
            .unwrap();
    let id = ed.apply(old).unwrap()[0];
    assert_eq!(ed.project().clip(id).unwrap().source, Source::Media(media));
}

#[test]
fn sequence_as_clip_source() {
    let (mut ed, v1, intro, _) = setup();
    let id = ed.apply(seq_clip(v1, intro, 1.0)).unwrap()[0];
    let c = ed.project().clip(id).unwrap();
    assert_eq!(c.source, Source::Sequence(intro));
    // Par défaut : toute la durée de la séquence source.
    assert_eq!((c.start, c.duration, c.source_in), (secs(1.0), secs(4.0), secs(0.0)));

    // Rogner à gauche avance dans la séquence source, comme pour un média.
    ed.apply(Command::TrimClip { clip_id: id, start: Some(secs(2.0)), end: None }).unwrap();
    let c = ed.project().clip(id).unwrap();
    assert_eq!((c.start, c.duration, c.source_in), (secs(2.0), secs(3.0), secs(1.0)));
    // Mais pas avant son début.
    assert!(ed.apply(Command::TrimClip { clip_id: id, start: Some(secs(0.0)), end: None }).is_err());
    // On peut dépasser sa fin : son contenu peut changer plus tard, le reste est vide.
    ed.apply(Command::TrimClip { clip_id: id, start: None, end: Some(secs(20.0)) }).unwrap();

    // La coupe garde la source et avance le point d'entrée.
    let right = ed.apply(Command::SplitClip { clip_id: id, at: secs(3.0) }).unwrap()[0];
    let r = ed.project().clip(right).unwrap();
    assert_eq!((r.source, r.source_in), (Source::Sequence(intro), secs(2.0)));

    // Une séquence a une image et un son : elle va aussi sur une piste audio.
    let a1 = track(&mut ed, None, TrackKind::Audio);
    ed.apply(seq_clip(a1, intro, 0.0)).unwrap();

    // Séquence inconnue, séquence vide sans durée donnée.
    assert!(ed.apply(seq_clip(v1, 999, 30.0)).is_err());
    let empty = sequence(&mut ed);
    let e = ed.apply(seq_clip(v1, empty, 30.0)).unwrap_err();
    assert!(e.0.contains("vide"), "{e}");
    let Command::AddClip { track_id, source_sequence_id, start, .. } = seq_clip(v1, empty, 30.0) else {
        unreachable!()
    };
    ed.apply(Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id,
        generator: None,
        audio_track_id: None,
        start,
        source_in: None,
        duration: Some(secs(2.0)),
    })
    .unwrap();
}

#[test]
fn cycles_are_refused() {
    let (mut ed, v1, intro, _) = setup();
    let main = ed.project().main().id;
    let intro_v2 = track(&mut ed, Some(intro), TrackKind::Video);

    // Une séquence dans elle-même.
    let e = ed.apply(seq_clip(v1, main, 0.0)).unwrap_err();
    assert!(e.0.contains("elle-même"), "{e}");

    // main contient intro ; intro ne peut plus contenir main.
    ed.apply(seq_clip(v1, intro, 0.0)).unwrap();
    let e = ed.apply(seq_clip(intro_v2, main, 0.0)).unwrap_err();
    assert!(e.0.contains("boucle"), "{e}");

    // Boucle indirecte : main → intro → deep, donc deep ne peut contenir ni intro ni main.
    let deep = sequence(&mut ed);
    let deep_v = track(&mut ed, Some(deep), TrackKind::Video);
    ed.apply(gen_clip(deep_v, Generator::Solid, 0.0)).unwrap();
    ed.apply(seq_clip(intro_v2, deep, 0.0)).unwrap();
    assert!(ed.apply(seq_clip(deep_v, main, 10.0)).is_err());
    assert!(ed.apply(seq_clip(deep_v, intro, 10.0)).is_err());

    // Utiliser deux fois la même séquence n'est pas une boucle.
    ed.apply(seq_clip(v1, intro, 10.0)).unwrap();
    ed.apply(seq_clip(v1, deep, 20.0)).unwrap();
}

#[test]
fn used_sequence_cannot_be_removed() {
    let (mut ed, v1, intro, _) = setup();
    let id = ed.apply(seq_clip(v1, intro, 0.0)).unwrap()[0];
    let e = ed.apply(Command::RemoveSequence { sequence_id: intro }).unwrap_err();
    assert!(e.0.contains(&format!("clip {id}")), "{e}");
    ed.apply(Command::RemoveClip { clip_id: id }).unwrap();
    ed.apply(Command::RemoveSequence { sequence_id: intro }).unwrap();
}

#[test]
fn generators() {
    let (mut ed, v1, _, _) = setup();
    let solid = ed.apply(gen_clip(v1, Generator::Solid, 0.0)).unwrap()[0];
    let c = ed.project().clip(solid).unwrap();
    assert_eq!(c.source, Source::Generator(Generator::Solid));
    // Pas de durée propre : 5 s par défaut, étirable à volonté, dans les deux sens.
    assert_eq!((c.duration, c.source_in), (secs(5.0), secs(0.0)));
    ed.apply(Command::MoveClip { clip_id: solid, track_id: None, start: secs(10.0) }).unwrap();
    ed.apply(Command::TrimClip { clip_id: solid, start: Some(secs(2.0)), end: Some(secs(60.0)) }).unwrap();
    let c = ed.project().clip(solid).unwrap();
    assert_eq!((c.start, c.duration, c.source_in), (secs(2.0), secs(58.0), secs(0.0)));

    ed.apply(gen_clip(v1, Generator::Text, 100.0)).unwrap();
    ed.apply(gen_clip(v1, Generator::Adjustment, 200.0)).unwrap();

    // Un générateur dessine : pas de piste audio, ni à la pose ni au déplacement.
    let a1 = track(&mut ed, None, TrackKind::Audio);
    let e = ed.apply(gen_clip(a1, Generator::Solid, 0.0)).unwrap_err();
    assert!(e.0.contains("piste vidéo"), "{e}");
    assert!(ed.apply(Command::MoveClip { clip_id: solid, track_id: Some(a1), start: secs(0.0) }).is_err());

    // Écriture JSON d'un agent.
    let cmd: Command = serde_json::from_str(&format!(
        r#"{{"type": "add_clip", "track_id": {v1}, "generator": "adjustment", "start": 300, "duration": 2}}"#
    ))
    .unwrap();
    let id = ed.apply(cmd).unwrap()[0];
    assert_eq!(ed.project().clip(id).unwrap().source, Source::Generator(Generator::Adjustment));
}

#[test]
fn sources_survive_save_and_have_a_stable_shape() {
    let (mut ed, v1, intro, media) = setup();
    ed.apply(seq_clip(v1, intro, 0.0)).unwrap();
    ed.apply(gen_clip(v1, Generator::Text, 10.0)).unwrap();
    ed.apply(media_clip(v1, media, 20.0)).unwrap();
    let text = ed.project().to_json();
    assert_eq!(&Project::from_json(&text).unwrap(), ed.project());

    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    let clips = &doc["sequences"][0]["tracks"][0]["clips"];
    assert_eq!(clips[0]["source"], serde_json::json!({ "sequence": intro }));
    assert_eq!(clips[1]["source"], serde_json::json!({ "generator": "text" }));
    assert_eq!(clips[2]["source"], serde_json::json!({ "media": media }));
}

#[test]
fn format_2_file_written_before_sources_still_opens() {
    // Écrit par la version qui a suivi l'étape 2a.1 : format 2, mais `media_id` sur le clip.
    let text = r#"{
        "format_version": 2, "name": "ancien", "next_id": 5,
        "media": [{"id": 2, "path": "a.mp4", "kind": "video", "duration": 10.0}],
        "sequences": [{
            "id": 1, "name": "Séquence 1",
            "settings": {"width": 1920, "height": 1080, "fps": {"num": 30, "den": 1}, "sample_rate": 48000},
            "tracks": [{"id": 3, "name": "V1", "kind": "video", "muted": false, "locked": false, "clips": [
                {"id": 4, "media_id": 2, "start": 0.0, "duration": 10.0, "source_in": 0.0, "effects": []}
            ]}]
        }]
    }"#;
    let p = Project::from_json(text).unwrap();
    assert_eq!(p.clip(4).unwrap().source, Source::Media(2));
}
