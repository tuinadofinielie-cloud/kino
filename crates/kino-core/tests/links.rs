//! Liaison de clips : l'image et le son d'une prise se déplacent, se rognent,
//! se coupent et se suppriment ensemble.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn import(ed: &mut Editor, path: &str, kind: MediaKind, has_audio: Option<bool>) -> Id {
    ed.apply(Command::ImportMedia {
        path: path.into(),
        kind,
        duration: if kind == MediaKind::Image { None } else { Some(secs(10.0)) },
        width: None,
        height: None,
        fps: None,
        has_audio,
    })
    .unwrap()[0]
}

fn add(track_id: Id, media_id: Id, start: f64, audio_track_id: Option<Id>) -> Command {
    Command::AddClip {
        track_id,
        media_id: Some(media_id),
        source_sequence_id: None,
        generator: None,
        start: secs(start),
        source_in: None,
        duration: Some(secs(4.0)),
        audio_track_id,
    }
}

fn track(ed: &mut Editor, kind: TrackKind) -> Id {
    ed.apply(Command::AddTrack { sequence_id: None, kind, name: None }).unwrap()[0]
}

/// Une piste vidéo, une piste audio, une vidéo de 10 s avec son posée à 2 s avec son son.
/// Renvoie (éditeur, piste vidéo, piste audio, média, clip image, clip son).
fn setup() -> (Editor, Id, Id, Id, Id, Id) {
    let mut ed = Editor::new(Project::new("liens"));
    let v = track(&mut ed, TrackKind::Video);
    let a = track(&mut ed, TrackKind::Audio);
    let media = import(&mut ed, "prise.mp4", MediaKind::Video, Some(true));
    let ids = ed.apply(add(v, media, 2.0, Some(a))).unwrap();
    (ed, v, a, media, ids[0], ids[1])
}

fn clip(ed: &Editor, id: Id) -> Clip {
    ed.project().clip(id).unwrap().clone()
}

/// (début, durée, point d'entrée) en secondes.
fn shape(ed: &Editor, id: Id) -> (f64, f64, f64) {
    let c = clip(ed, id);
    (c.start.as_secs(), c.duration.as_secs(), c.source_in.as_secs())
}

#[test]
fn add_clip_lays_the_sound_beside_the_image() {
    let (ed, v, a, media, pic, snd) = setup();
    let (p, s) = (clip(&ed, pic), clip(&ed, snd));
    assert_eq!(shape(&ed, pic), shape(&ed, snd));
    assert_eq!((p.source, s.source), (Source::Media(media), Source::Media(media)));
    assert!(p.link.is_some());
    assert_eq!(p.link, s.link);
    let seq = ed.project().main();
    assert_eq!(seq.tracks.iter().find(|t| t.id == v).unwrap().clips[0].id, pic);
    assert_eq!(seq.tracks.iter().find(|t| t.id == a).unwrap().clips[0].id, snd);
}

#[test]
fn audio_track_id_refusals() {
    let (mut ed, v, a, _, _, _) = setup();
    let mute = import(&mut ed, "muette.mp4", MediaKind::Video, Some(false));
    let e = ed.apply(add(v, mute, 20.0, Some(a))).unwrap_err();
    assert!(e.0.contains("pas de son"), "{e}");
    let photo = import(&mut ed, "photo.png", MediaKind::Image, None);
    assert!(ed.apply(add(v, photo, 20.0, Some(a))).is_err());
    // Le son sur une piste vidéo, ou l'image sur une piste audio : refusés.
    let media = import(&mut ed, "b.mp4", MediaKind::Video, Some(true));
    let v2 = track(&mut ed, TrackKind::Video);
    let e = ed.apply(add(v, media, 20.0, Some(v2))).unwrap_err();
    assert!(e.0.contains("pas une piste audio"), "{e}");
    let e = ed.apply(add(a, media, 20.0, Some(a))).unwrap_err();
    assert!(e.0.contains("pas une piste vidéo"), "{e}");
    let solid = Command::AddClip {
        track_id: v,
        media_id: None,
        source_sequence_id: None,
        generator: Some(Generator::Solid),
        start: secs(20.0),
        source_in: None,
        duration: None,
        audio_track_id: Some(a),
    };
    assert!(ed.apply(solid).unwrap_err().0.contains("générateur"));
    // Le son ne trouve pas de place : rien n'est posé, pas même l'image.
    let before = ed.project().clone();
    let e = ed.apply(add(v2, media, 3.0, Some(a))).unwrap_err();
    assert!(e.0.contains("chevauchement"), "{e}");
    assert_eq!(ed.project(), &before);
}

#[test]
fn moving_one_moves_the_group() {
    let (mut ed, v, a, media, pic, snd) = setup();
    ed.apply(Command::MoveClip { clip_id: snd, track_id: None, start: secs(5.0) }).unwrap();
    assert_eq!((shape(&ed, pic).0, shape(&ed, snd).0), (5.0, 5.0));

    // Changer de piste : seul le clip désigné change de piste, l'autre suit dans le temps.
    let v2 = track(&mut ed, TrackKind::Video);
    ed.apply(Command::MoveClip { clip_id: pic, track_id: Some(v2), start: secs(6.0) }).unwrap();
    let seq = ed.project().main();
    assert_eq!(seq.tracks.iter().find(|t| t.id == v2).unwrap().clips[0].id, pic);
    assert!(seq.tracks.iter().find(|t| t.id == v).unwrap().clips.is_empty());
    assert_eq!(shape(&ed, snd).0, 6.0);

    // Le son percuterait un autre clip : tout est refusé.
    ed.apply(add(a, media, 12.0, None)).unwrap();
    let e = ed.apply(Command::MoveClip { clip_id: pic, track_id: None, start: secs(9.0) }).unwrap_err();
    assert!(e.0.contains("chevauchement"), "{e}");
    assert_eq!(shape(&ed, pic).0, 6.0);
}

#[test]
fn a_group_keeps_its_offsets() {
    // Montage en L : le son déborde d'une seconde après l'image.
    let (mut ed, _, _, _, pic, snd) = setup();
    ed.apply(Command::UnlinkClips { clip_ids: vec![snd] }).unwrap();
    ed.apply(Command::TrimClip { clip_id: snd, start: None, end: Some(secs(7.0)) }).unwrap();
    ed.apply(Command::LinkClips { clip_ids: vec![pic, snd] }).unwrap();

    // Le bord droit de l'image recule d'une seconde : celui du son aussi.
    ed.apply(Command::TrimClip { clip_id: pic, start: None, end: Some(secs(5.0)) }).unwrap();
    assert_eq!((shape(&ed, pic), shape(&ed, snd)), ((2.0, 3.0, 0.0), (2.0, 4.0, 0.0)));
    // Rogner à gauche avance les deux sources ensemble.
    ed.apply(Command::TrimClip { clip_id: snd, start: Some(secs(3.0)), end: None }).unwrap();
    assert_eq!((shape(&ed, pic), shape(&ed, snd)), ((3.0, 2.0, 1.0), (3.0, 3.0, 1.0)));
    // Le déplacement aussi garde l'écart.
    ed.apply(Command::MoveClip { clip_id: pic, track_id: None, start: secs(0.0) }).unwrap();
    assert_eq!((clip(&ed, pic).end().as_secs(), clip(&ed, snd).end().as_secs()), (2.0, 3.0));
    // Un rognage qui viderait l'un des clips est refusé pour tous.
    let e = ed.apply(Command::TrimClip { clip_id: snd, start: Some(secs(2.5)), end: None }).unwrap_err();
    assert!(e.0.contains("positive"), "{e}");
    assert_eq!(shape(&ed, snd), (0.0, 3.0, 1.0));
}

#[test]
fn split_cuts_the_whole_group() {
    let (mut ed, _, _, _, pic, snd) = setup();
    let rights = ed.apply(Command::SplitClip { clip_id: pic, at: secs(3.0) }).unwrap();
    assert_eq!(rights.len(), 2);
    let (rp, rs) = (clip(&ed, rights[0]), clip(&ed, rights[1]));
    assert_eq!((shape(&ed, rights[0]), shape(&ed, rights[1])), ((3.0, 3.0, 1.0), (3.0, 3.0, 1.0)));
    assert_eq!((clip(&ed, pic).duration, clip(&ed, snd).duration), (secs(1.0), secs(1.0)));
    // Les moitiés gauches restent liées entre elles, les droites aussi, chacune de son côté.
    assert_eq!(clip(&ed, pic).link, clip(&ed, snd).link);
    assert_eq!(rp.link, rs.link);
    assert!(rp.link.is_some());
    assert_ne!(rp.link, clip(&ed, pic).link);

    // Le clip lié que la coupe ne traverse pas reste entier.
    ed.apply(Command::UnlinkClips { clip_ids: vec![rights[1]] }).unwrap();
    ed.apply(Command::TrimClip { clip_id: rights[1], start: None, end: Some(secs(4.0)) }).unwrap();
    ed.apply(Command::LinkClips { clip_ids: vec![rights[0], rights[1]] }).unwrap();
    let more = ed.apply(Command::SplitClip { clip_id: rights[0], at: secs(5.0) }).unwrap();
    assert_eq!(more.len(), 1);
    assert_eq!(clip(&ed, more[0]).link, None);
    assert_eq!(clip(&ed, rights[0]).link, clip(&ed, rights[1]).link);
    assert_eq!(shape(&ed, rights[1]), (3.0, 1.0, 1.0));
}

#[test]
fn remove_and_speed_act_on_the_group() {
    let (mut ed, _, _, _, pic, snd) = setup();
    ed.apply(Command::SetClipSpeed { clip_id: snd, speed: Speed::from_ratio(0.5), keep_duration: false }).unwrap();
    assert_eq!((clip(&ed, pic).duration, clip(&ed, snd).duration), (secs(8.0), secs(8.0)));
    assert_eq!(clip(&ed, pic).speed, Speed::from_ratio(0.5));

    ed.apply(Command::RemoveClip { clip_id: pic }).unwrap();
    assert!(ed.project().clip(pic).is_none() && ed.project().clip(snd).is_none());
    ed.undo();
    assert!(ed.project().clip(snd).is_some());
}

#[test]
fn a_group_left_alone_dissolves() {
    let (mut ed, _, a, _, pic, snd) = setup();
    // La piste audio part avec le son : l'image n'est plus liée à rien.
    ed.apply(Command::RemoveTrack { track_id: a }).unwrap();
    assert_eq!(clip(&ed, pic).link, None);
    ed.undo();
    ed.apply(Command::UnlinkClips { clip_ids: vec![pic] }).unwrap();
    assert_eq!((clip(&ed, pic).link, clip(&ed, snd).link), (None, None));
    let e = ed.apply(Command::UnlinkClips { clip_ids: vec![snd] }).unwrap_err();
    assert!(e.0.contains("lié à aucun"), "{e}");
}

#[test]
fn linking_rules() {
    let (mut ed, _, a, media, pic, snd) = setup();
    // Lier un troisième clip au groupe : les trois bougent ensemble.
    let music = ed.apply(add(a, media, 10.0, None)).unwrap()[0];
    ed.apply(Command::LinkClips { clip_ids: vec![music, pic] }).unwrap();
    let link = clip(&ed, pic).link;
    assert!([snd, music].iter().all(|&id| clip(&ed, id).link == link));
    ed.apply(Command::MoveClip { clip_id: music, track_id: None, start: secs(11.0) }).unwrap();
    assert_eq!((shape(&ed, pic).0, shape(&ed, snd).0), (3.0, 3.0));
    // En détacher un laisse les deux autres liés.
    ed.apply(Command::UnlinkClips { clip_ids: vec![music] }).unwrap();
    assert_eq!((clip(&ed, pic).link, clip(&ed, music).link), (link, None));

    assert!(ed.apply(Command::LinkClips { clip_ids: vec![music] }).is_err());
    assert!(ed.apply(Command::LinkClips { clip_ids: vec![music, music] }).is_err());
    assert!(ed.apply(Command::LinkClips { clip_ids: vec![music, 999] }).is_err());
    // D'une séquence à l'autre : refusé.
    let other = ed
        .apply(Command::AddSequence { name: None, width: None, height: None, fps: None, sample_rate: None })
        .unwrap()[0];
    let t = ed.apply(Command::AddTrack { sequence_id: Some(other), kind: TrackKind::Video, name: None }).unwrap()[0];
    let far = ed.apply(add(t, media, 0.0, None)).unwrap()[0];
    let e = ed.apply(Command::LinkClips { clip_ids: vec![pic, far] }).unwrap_err();
    assert!(e.0.contains("même séquence"), "{e}");

    // Un clip lié sur une piste verrouillée bloque le groupe.
    ed.apply(Command::SetTrackFlags { track_id: a, muted: None, locked: Some(true) }).unwrap();
    let e = ed.apply(Command::MoveClip { clip_id: pic, track_id: None, start: secs(0.0) }).unwrap_err();
    assert!(e.0.contains("verrouillée"), "{e}");
}

#[test]
fn links_in_files_and_commands() {
    let (ed, _, _, _, pic, _) = setup();
    let text = ed.project().to_json();
    assert_eq!(&Project::from_json(&text).unwrap(), ed.project());
    // Fichier d'avant les liaisons : aucun clip lié.
    let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    for t in doc["sequences"][0]["tracks"].as_array_mut().unwrap() {
        t["clips"][0].as_object_mut().unwrap().remove("link");
    }
    let p = Project::from_json(&doc.to_string()).unwrap();
    assert_eq!(p.clip(pic).unwrap().link, None);

    let cmd: Command = serde_json::from_str(r#"{"type": "link_clips", "clip_ids": [3, 4]}"#).unwrap();
    assert_eq!(cmd, Command::LinkClips { clip_ids: vec![3, 4] });
    let cmd: Command =
        serde_json::from_str(r#"{"type": "add_clip", "track_id": 1, "media_id": 2, "start": 0, "audio_track_id": 5}"#)
            .unwrap();
    assert!(matches!(cmd, Command::AddClip { audio_track_id: Some(5), .. }));
}
