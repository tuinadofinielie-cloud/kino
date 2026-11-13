//! Vitesse d'un clip : ralenti, accéléré, inversé ; rognage et coupe en tiennent compte.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn speed(clip_id: Id, ratio: f64, keep_duration: bool) -> Command {
    Command::SetClipSpeed { clip_id, speed: Speed::from_ratio(ratio), keep_duration }
}

fn add(track_id: Id, media_id: Option<Id>, generator: Option<Generator>, start: f64) -> Command {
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

/// Piste vidéo à 30 i/s, média de 10 s, clip posé à 0 sur toute sa longueur.
fn setup() -> (Editor, Id, Id, Id) {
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
    let clip = ed.apply(add(track, Some(media), None, 0.0)).unwrap()[0];
    (ed, track, media, clip)
}

fn clip(ed: &Editor, id: Id) -> Clip {
    ed.project().clip(id).unwrap().clone()
}

/// (début, durée, point d'entrée) en secondes, pour des assertions lisibles.
fn shape(c: &Clip) -> (f64, f64, f64) {
    (c.start.as_secs(), c.duration.as_secs(), c.source_in.as_secs())
}

#[test]
fn slow_motion_and_fast_forward_keep_the_content() {
    let (mut ed, _, _, id) = setup();
    ed.apply(speed(id, 0.5, false)).unwrap();
    let c = clip(&ed, id);
    assert_eq!(shape(&c), (0.0, 20.0, 0.0));
    assert_eq!(c.span(), secs(10.0));
    assert_eq!(c.source_time(secs(4.0)), secs(2.0));

    ed.apply(speed(id, 2.0, false)).unwrap();
    let c = clip(&ed, id);
    assert_eq!(shape(&c), (0.0, 5.0, 0.0));
    assert_eq!(c.source_time(secs(1.0)), secs(2.0));

    // Retour à la normale : le clip retrouve sa longueur d'origine.
    ed.apply(speed(id, 1.0, false)).unwrap();
    assert_eq!(shape(&clip(&ed, id)), (0.0, 10.0, 0.0));
}

#[test]
fn keep_duration_changes_the_source_range() {
    let (mut ed, _, _, id) = setup();
    // Deux fois plus vite sur 10 s : il faudrait 20 s de source.
    let e = ed.apply(speed(id, 2.0, true)).unwrap_err();
    assert!(e.0.contains("dépasse la fin"), "{e}");
    ed.apply(speed(id, 0.5, true)).unwrap();
    let c = clip(&ed, id);
    assert_eq!((c.duration, c.span()), (secs(10.0), secs(5.0)));
}

#[test]
fn reversed_clip_plays_the_same_range_backwards() {
    let (mut ed, _, _, id) = setup();
    ed.apply(speed(id, -1.0, false)).unwrap();
    let c = clip(&ed, id);
    assert_eq!(shape(&c), (0.0, 10.0, 0.0));
    assert_eq!(c.source_time(Time::ZERO), secs(10.0));
    assert_eq!(c.source_time(secs(4.0)), secs(6.0));

    // Rogner à droite enlève le début de la source ; le bord gauche montre toujours la fin.
    ed.apply(Command::TrimClip { clip_id: id, start: None, end: Some(secs(8.0)) }).unwrap();
    let c = clip(&ed, id);
    assert_eq!(shape(&c), (0.0, 8.0, 2.0));
    assert_eq!(c.source_time(Time::ZERO), secs(10.0));

    // Rogner à gauche : le contenu ne glisse pas (l'instant 1 de la timeline montrait la source à 9).
    ed.apply(Command::TrimClip { clip_id: id, start: Some(secs(1.0)), end: None }).unwrap();
    let c = clip(&ed, id);
    assert_eq!(shape(&c), (1.0, 7.0, 2.0));
    assert_eq!(c.source_time(Time::ZERO), secs(9.0));

    // Étirer au-delà de la source : refusé, dans les deux sens.
    assert!(ed.apply(Command::TrimClip { clip_id: id, start: None, end: Some(secs(11.0)) }).is_err());
    assert!(ed.apply(Command::TrimClip { clip_id: id, start: Some(secs(-0.5)), end: None }).is_err());
}

#[test]
fn split_keeps_every_frame_where_it_was() {
    // À l'envers.
    let (mut ed, _, _, id) = setup();
    ed.apply(speed(id, -1.0, false)).unwrap();
    let before = clip(&ed, id);
    let right = ed.apply(Command::SplitClip { clip_id: id, at: secs(5.0) }).unwrap()[0];
    let (l, r) = (clip(&ed, id), clip(&ed, right));
    assert_eq!((shape(&l), shape(&r)), ((0.0, 5.0, 5.0), (5.0, 5.0, 0.0)));
    for t in [0.0, 2.0, 4.9] {
        assert_eq!(l.source_time(secs(t)), before.source_time(secs(t)), "gauche, t={t}");
    }
    for t in [5.0, 7.0, 9.9] {
        assert_eq!(r.source_time(secs(t - 5.0)), before.source_time(secs(t)), "droite, t={t}");
    }
    assert_eq!(r.speed, Speed::from_ratio(-1.0));

    // Accéléré.
    let (mut ed, _, _, id) = setup();
    ed.apply(speed(id, 2.0, false)).unwrap();
    let right = ed.apply(Command::SplitClip { clip_id: id, at: secs(2.0) }).unwrap()[0];
    assert_eq!(shape(&clip(&ed, right)), (2.0, 3.0, 4.0));
    assert_eq!(clip(&ed, id).span() + clip(&ed, right).span(), secs(10.0));
}

#[test]
fn trimming_a_slow_clip_advances_the_source_at_its_speed() {
    let (mut ed, _, _, id) = setup();
    ed.apply(speed(id, 0.5, false)).unwrap();
    ed.apply(Command::TrimClip { clip_id: id, start: Some(secs(2.0)), end: None }).unwrap();
    assert_eq!(shape(&clip(&ed, id)), (2.0, 18.0, 1.0));
}

#[test]
fn refusals() {
    let (mut ed, track, media, id) = setup();
    for bad in [0.0, 0.001, -0.005, 200.0, -101.0] {
        assert!(ed.apply(speed(id, bad, false)).is_err(), "{bad}");
    }
    // Ralentir allonge le clip : refusé s'il mord sur le suivant.
    ed.apply(add(track, Some(media), None, 15.0)).unwrap();
    let e = ed.apply(speed(id, 0.5, false)).unwrap_err();
    assert!(e.0.contains("chevauchement"), "{e}");
    // Rien ne défile dans un générateur.
    let solid = ed.apply(add(track, None, Some(Generator::Solid), 40.0)).unwrap()[0];
    let e = ed.apply(speed(solid, 2.0, false)).unwrap_err();
    assert!(e.0.contains("ne défile pas"), "{e}");
}

#[test]
fn speed_in_files_and_commands() {
    let (mut ed, _, _, id) = setup();
    ed.apply(speed(id, -0.25, false)).unwrap();
    let text = ed.project().to_json();
    assert!(text.contains("\"speed\": -0.25"), "{text}");
    assert_eq!(&Project::from_json(&text).unwrap(), ed.project());
    // Pas de vitesse dans le fichier (versions précédentes) : vitesse normale.
    let old = text.replace("\"speed\": -0.25", "\"speed\": 1.0");
    let doc: serde_json::Value = serde_json::from_str(&old).unwrap();
    let mut doc = doc;
    doc["sequences"][0]["tracks"][0]["clips"][0].as_object_mut().unwrap().remove("speed");
    let p = Project::from_json(&doc.to_string()).unwrap();
    assert_eq!(p.clip(id).unwrap().speed, Speed::NORMAL);

    let cmd: Command =
        serde_json::from_str(r#"{"type": "set_clip_speed", "clip_id": 3, "speed": 1.5, "keep_duration": true}"#)
            .unwrap();
    assert_eq!(cmd, Command::SetClipSpeed { clip_id: 3, speed: Speed(1_500_000), keep_duration: true });
}

#[test]
fn ntsc_rates_stay_on_the_grid() {
    let mut ed = Editor::new(Project::new("ntsc"));
    let seq = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: seq,
        name: None,
        width: None,
        height: None,
        fps: Some(Fps::new(30000, 1001)),
    })
    .unwrap();
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "b.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(7.3)),
            width: None,
            height: None,
            fps: None,
            has_audio: None,
        })
        .unwrap()[0];
    let id = ed.apply(add(track, Some(media), None, 0.0)).unwrap()[0];
    let fps = Fps::new(30000, 1001);
    for ratio in [0.3, 1.7, -0.45, 3.0] {
        ed.apply(speed(id, ratio, false)).unwrap();
        let c = clip(&ed, id);
        assert_eq!(fps.snap(c.duration), c.duration, "durée hors grille à {ratio}");
        assert!(c.span() <= secs(7.3) + fps.frame(), "plage de source trop longue à {ratio}");
    }
}
