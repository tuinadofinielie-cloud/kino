//! Copier des clips : `duplicate_clip` dans une séquence, `paste_clip` d'où l'on veut.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn add_track(ed: &mut Editor, sequence_id: Option<Id>, kind: TrackKind) -> Id {
    ed.apply(Command::AddTrack { sequence_id, kind, name: None }).unwrap()[0]
}

fn add(track_id: Id, media_id: Id, start: f64, audio_track_id: Option<Id>) -> Command {
    Command::AddClip {
        track_id,
        media_id: Some(media_id),
        source_sequence_id: None,
        generator: None,
        start: secs(start),
        source_in: Some(secs(1.0)),
        duration: Some(secs(4.0)),
        audio_track_id,
    }
}

/// Pistes V1 et A1, vidéo de 30 s avec son, un clip de 4 s à 2 s portant un effet
/// animé, une opacité et un repère. Renvoie (éditeur, V1, A1, média, clip).
fn setup() -> (Editor, Id, Id, Id, Id) {
    let mut ed = Editor::new(Project::new("copies"));
    let v = add_track(&mut ed, None, TrackKind::Video);
    let a = add_track(&mut ed, None, TrackKind::Audio);
    let media = ed
        .apply(Command::ImportMedia {
            path: "rush.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(30.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let clip = ed.apply(add(v, media, 2.0, None)).unwrap()[0];
    let fx = ed
        .apply(Command::AddEffect { clip_id: clip, kind: "gaussian_blur".into(), params: Default::default() })
        .unwrap()[0];
    for (t, r) in [(0.0, 0.0), (2.0, 8.0)] {
        ed.apply(Command::SetKeyframe {
            effect_id: fx,
            param: "radius".into(),
            time: secs(t),
            value: Value::Number(r),
            interp: Interp::Smooth,
        })
        .unwrap();
    }
    ed.apply(Command::SetClipProp { clip_id: clip, name: "opacity".into(), value: Value::Number(0.5) }).unwrap();
    ed.apply(Command::AddMarker {
        sequence_id: None,
        clip_id: Some(clip),
        time: secs(1.0),
        duration: Time::ZERO,
        name: "ici".into(),
        note: String::new(),
        color: MarkerColor::Red,
    })
    .unwrap();
    (ed, v, a, media, clip)
}

fn clip(ed: &Editor, id: Id) -> Clip {
    ed.project().clip(id).unwrap().clone()
}

/// Le contenu d'un clip, sans ce qui doit changer d'une copie à l'autre.
fn content(c: &Clip) -> String {
    let mut c = c.clone();
    c.id = 0;
    c.start = Time::ZERO;
    c.link = None;
    c.effects.iter_mut().for_each(|e| e.id = 0);
    c.markers.iter_mut().for_each(|m| m.id = 0);
    format!("{c:?}")
}

#[test]
fn duplicate_copies_everything_with_new_ids() {
    let (mut ed, _, _, _, original) = setup();
    let before = clip(&ed, original);
    let ids = ed.apply(Command::DuplicateClip { clip_id: original, track_id: None, start: secs(10.0) }).unwrap();
    assert_eq!(ids.len(), 1);
    let copy = clip(&ed, ids[0]);
    assert_eq!(copy.start, secs(10.0));
    assert_eq!(content(&copy), content(&before));
    assert_ne!(copy.effects[0].id, before.effects[0].id);
    assert_ne!(copy.markers[0].id, before.markers[0].id);
    assert_eq!(clip(&ed, original), before);
    // Sur l'original : refusé, la place est prise.
    let e = ed.apply(Command::DuplicateClip { clip_id: original, track_id: None, start: secs(3.0) }).unwrap_err();
    assert!(e.0.contains("chevauchement"), "{e}");
}

#[test]
fn duplicate_brings_the_linked_clips() {
    let (mut ed, v, a, media, _) = setup();
    let pair = ed.apply(add(v, media, 10.0, Some(a))).unwrap();
    let v2 = add_track(&mut ed, None, TrackKind::Video);
    let ids = ed.apply(Command::DuplicateClip { clip_id: pair[0], track_id: Some(v2), start: secs(20.0) }).unwrap();
    assert_eq!(ids.len(), 2);
    let (cv, ca) = (clip(&ed, ids[0]), clip(&ed, ids[1]));
    assert_eq!((cv.start, ca.start), (secs(20.0), secs(20.0)));
    assert!(cv.link.is_some() && cv.link == ca.link);
    assert_ne!(cv.link, clip(&ed, pair[0]).link);
    assert_eq!(ed.project().main().tracks.iter().find(|t| t.id == v2).unwrap().clips[0].id, ids[0]);
    assert_eq!(ed.project().main().tracks.iter().find(|t| t.id == a).unwrap().clips[1].id, ids[1]);
    // Le groupe d'origine n'a pas bougé et reste à deux.
    assert_eq!(clip(&ed, pair[0]).link, clip(&ed, pair[1]).link);
}

#[test]
fn duplicate_reads_locked_tracks_but_does_not_write_there() {
    let (mut ed, v, _, _, original) = setup();
    let v2 = add_track(&mut ed, None, TrackKind::Video);
    ed.apply(Command::SetTrackFlags { track_id: v, muted: None, locked: Some(true) }).unwrap();
    ed.apply(Command::DuplicateClip { clip_id: original, track_id: Some(v2), start: secs(0.0) }).unwrap();
    let e = ed.apply(Command::DuplicateClip { clip_id: original, track_id: None, start: secs(20.0) }).unwrap_err();
    assert!(e.0.contains("verrouillée"), "{e}");
    // Vers une autre séquence : c'est le rôle de paste_clip.
    let other = ed
        .apply(Command::AddSequence { name: None, width: None, height: None, fps: None, sample_rate: None })
        .unwrap()[0];
    let t = add_track(&mut ed, Some(other), TrackKind::Video);
    let e = ed.apply(Command::DuplicateClip { clip_id: original, track_id: Some(t), start: secs(0.0) }).unwrap_err();
    assert!(e.0.contains("paste_clip"), "{e}");
}

#[test]
fn paste_into_another_sequence() {
    let (mut ed, _, _, _, original) = setup();
    let other = ed
        .apply(Command::AddSequence {
            name: None,
            width: None,
            height: None,
            fps: Some(Fps::new(25, 1)),
            sample_rate: None,
        })
        .unwrap()[0];
    let t = add_track(&mut ed, Some(other), TrackKind::Video);
    // Le clip tel que get_project le montre, passé en JSON comme le ferait un agent.
    let json = serde_json::to_value(clip(&ed, original)).unwrap();
    let cmd: Command =
        serde_json::from_value(serde_json::json!({ "type": "paste_clip", "track_id": t, "start": 1.01, "clip": json }))
            .unwrap();
    let id = ed.apply(cmd).unwrap()[0];
    let copy = clip(&ed, id);
    // 1,01 s tombe sur l'image la plus proche à 25 i/s.
    assert_eq!(copy.start, secs(1.0));
    assert_eq!(content(&copy), content(&clip(&ed, original)));
    assert_eq!(ed.project().sequence(other).unwrap().tracks[0].clips[0].id, id);
}

#[test]
fn a_pasted_clip_is_checked_like_a_new_one() {
    let (mut ed, v, a, _, original) = setup();
    let base = clip(&ed, original);
    let paste = |track_id, clip: Clip| Command::PasteClip { track_id, start: secs(20.0), clip: Box::new(clip) };
    let refused = |ed: &mut Editor, track, c: Clip, what: &str| {
        let e = ed.apply(paste(track, c)).unwrap_err();
        assert!(e.0.contains(what), "attendu « {what} » : {e}");
    };

    // L'opacité ne va pas sur une piste audio.
    refused(&mut ed, a, base.clone(), "opacity");
    let mut c = base.clone();
    c.speed = Speed::from_ratio(500.0);
    refused(&mut ed, v, c, "vitesse");
    let mut c = base.clone();
    c.source = Source::Media(999);
    refused(&mut ed, v, c, "introuvable");
    let mut c = base.clone();
    c.source = Source::Generator(Generator::Solid);
    c.speed = Speed::from_ratio(2.0);
    refused(&mut ed, v, c, "ne défile pas");
    let mut c = base.clone();
    c.effects[0].kind = String::new();
    refused(&mut ed, v, c, "effet vide");
    let mut c = base.clone();
    c.effects[0].params.insert("radius".into(), Param::Animated(Vec::new()));
    refused(&mut ed, v, c, "aucune image clé");
    let mut c = base.clone();
    let Some(Param::Animated(keys)) = c.effects[0].params.get_mut("radius") else { panic!() };
    keys[1].value = Value::Text("beaucoup".into());
    refused(&mut ed, v, c, "ne s'anime pas");
    let mut c = base.clone();
    let Some(Param::Animated(keys)) = c.effects[0].params.get_mut("radius") else { panic!() };
    keys[1].value = Value::Point(Point { x: 1.0, y: 2.0 });
    assert!(ed.apply(paste(v, c)).is_err(), "types mélangés dans une animation");
    let mut c = base.clone();
    c.props.insert("opacity".into(), Param::Static(Value::Number(3.0)));
    refused(&mut ed, v, c, "opacity");
    let mut c = base.clone();
    c.source_in = secs(28.0);
    refused(&mut ed, v, c, "dépasse");

    // Une liaison venue d'ailleurs est ignorée.
    let mut c = base;
    c.link = Some(original);
    let id = ed.apply(paste(v, c)).unwrap()[0];
    assert_eq!(clip(&ed, id).link, None);
}
