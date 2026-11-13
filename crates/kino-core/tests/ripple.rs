//! Montage en décalage : supprimer en refermant le trou, insérer en poussant la suite.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

struct Fixture {
    ed: Editor,
    v: Id,
    a: Id,
    media: Id,
}

impl Fixture {
    /// Une piste vidéo, une piste audio, une vidéo de 60 s avec son.
    fn new() -> Fixture {
        let mut ed = Editor::new(Project::new("décalage"));
        let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
        let a = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
        let media = ed
            .apply(Command::ImportMedia {
                path: "rush.mp4".into(),
                kind: MediaKind::Video,
                duration: Some(secs(60.0)),
                width: None,
                height: None,
                fps: None,
                has_audio: Some(true),
            })
            .unwrap()[0];
        Fixture { ed, v, a, media }
    }

    fn add_cmd(&self, track: Id, start: f64, duration: f64, audio: Option<Id>) -> Command {
        Command::AddClip {
            track_id: track,
            media_id: Some(self.media),
            source_sequence_id: None,
            generator: None,
            start: secs(start),
            source_in: None,
            duration: Some(secs(duration)),
            audio_track_id: audio,
        }
    }

    fn add(&mut self, track: Id, start: f64, duration: f64, audio: Option<Id>) -> Vec<Id> {
        let cmd = self.add_cmd(track, start, duration, audio);
        self.ed.apply(cmd).unwrap()
    }

    fn insert(
        &mut self,
        track: Id,
        start: f64,
        duration: f64,
        audio: Option<Id>,
        all_tracks: bool,
    ) -> Result<Vec<Id>, EditError> {
        let Command::AddClip {
            track_id,
            media_id,
            source_sequence_id,
            generator,
            start,
            source_in,
            duration,
            audio_track_id,
        } = self.add_cmd(track, start, duration, audio)
        else {
            unreachable!()
        };
        self.ed.apply(Command::InsertClip {
            track_id,
            media_id,
            source_sequence_id,
            generator,
            start,
            source_in,
            duration,
            audio_track_id,
            all_tracks,
        })
    }

    fn ripple(&mut self, clip_id: Id, all_tracks: bool) -> Result<Vec<Id>, EditError> {
        self.ed.apply(Command::RippleDelete { clip_id, all_tracks })
    }

    /// (début, fin) de chaque clip de la piste, en secondes.
    fn layout(&self, track: Id) -> Vec<(f64, f64)> {
        let t = self.ed.project().main().tracks.iter().find(|t| t.id == track).unwrap();
        t.clips.iter().map(|c| (c.start.as_secs(), c.end().as_secs())).collect()
    }
}

#[test]
fn ripple_delete_closes_the_gap() {
    let mut f = Fixture::new();
    f.add(f.v, 0.0, 5.0, None);
    let c2 = f.add(f.v, 5.0, 5.0, None)[0];
    f.add(f.v, 12.0, 3.0, None);
    f.ripple(c2, false).unwrap();
    assert_eq!(f.layout(f.v), [(0.0, 5.0), (7.0, 10.0)]);
}

#[test]
fn ripple_delete_takes_the_linked_sound_along() {
    let mut f = Fixture::new();
    f.add(f.v, 0.0, 4.0, Some(f.a));
    let pair = f.add(f.v, 4.0, 4.0, Some(f.a));
    f.add(f.v, 10.0, 2.0, Some(f.a));
    f.ripple(pair[1], false).unwrap();
    assert_eq!(f.layout(f.v), [(0.0, 4.0), (6.0, 8.0)]);
    assert_eq!(f.layout(f.a), f.layout(f.v));
}

#[test]
fn a_linked_clip_cannot_be_left_behind() {
    let mut f = Fixture::new();
    let lone = f.add(f.v, 0.0, 3.0, None)[0];
    f.add(f.v, 3.0, 4.0, Some(f.a));
    // Seule la piste vidéo reculerait : l'image partirait sans son son.
    let e = f.ripple(lone, false).unwrap_err();
    assert!(e.0.contains("lié") && e.0.contains("all_tracks"), "{e}");
    f.ripple(lone, true).unwrap();
    assert_eq!((f.layout(f.v), f.layout(f.a)), (vec![(0.0, 4.0)], vec![(0.0, 4.0)]));
}

#[test]
fn all_tracks_needs_the_gap_free_everywhere() {
    let mut f = Fixture::new();
    f.add(f.v, 0.0, 5.0, None);
    let c2 = f.add(f.v, 5.0, 5.0, None)[0];
    f.add(f.v, 10.0, 5.0, None);
    // De la musique sous toute la scène.
    f.add(f.a, 3.0, 17.0, None);
    let e = f.ripple(c2, true).unwrap_err();
    assert!(e.0.contains("occupe l'espace"), "{e}");
    f.ripple(c2, false).unwrap();
    assert_eq!(f.layout(f.v), [(0.0, 5.0), (5.0, 10.0)]);
    assert_eq!(f.layout(f.a), [(3.0, 20.0)]);
}

#[test]
fn all_tracks_moves_markers_and_skips_locked_tracks() {
    let mut f = Fixture::new();
    let c1 = f.add(f.v, 0.0, 5.0, None)[0];
    f.add(f.a, 8.0, 2.0, None);
    let v2 = f.ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    f.add(v2, 8.0, 2.0, None);
    f.ed.apply(Command::SetTrackFlags { track_id: v2, muted: None, locked: Some(true) }).unwrap();
    let marker = |t: f64| Command::AddMarker {
        sequence_id: None,
        clip_id: None,
        time: secs(t),
        duration: Time::ZERO,
        name: String::new(),
        note: String::new(),
        color: MarkerColor::Blue,
    };
    let before = f.ed.apply(marker(1.0)).unwrap()[0];
    let after = f.ed.apply(marker(9.0)).unwrap()[0];
    f.ripple(c1, true).unwrap();
    assert_eq!(f.layout(f.a), [(3.0, 5.0)]);
    assert_eq!(f.layout(v2), [(8.0, 10.0)]);
    let p = f.ed.project();
    assert_eq!((p.marker(before).unwrap().time, p.marker(after).unwrap().time), (secs(1.0), secs(4.0)));
}

#[test]
fn insert_pushes_the_rest_and_cuts_what_it_lands_on() {
    let mut f = Fixture::new();
    let c1 = f.add(f.v, 0.0, 5.0, None)[0];
    f.add(f.v, 5.0, 5.0, None);
    // Sur une coupe : la suite recule de 3 s.
    let new = f.insert(f.v, 5.0, 3.0, None, false).unwrap();
    assert_eq!(new.len(), 1);
    assert_eq!(f.layout(f.v), [(0.0, 5.0), (5.0, 8.0), (8.0, 13.0)]);
    // Au milieu d'un clip : il est coupé, sa fin repart après le nouveau, sans glisser.
    f.insert(f.v, 2.0, 1.0, None, false).unwrap();
    assert_eq!(f.layout(f.v), [(0.0, 2.0), (2.0, 3.0), (3.0, 6.0), (6.0, 9.0), (9.0, 14.0)]);
    let right = &f.ed.project().main().tracks[0].clips[2];
    assert_eq!((right.source_in, f.ed.project().clip(c1).unwrap().duration), (secs(2.0), secs(2.0)));
    // Rien n'a bougé sur la piste audio.
    assert!(f.layout(f.a).is_empty());
}

#[test]
fn insert_with_sound_pushes_both_tracks() {
    let mut f = Fixture::new();
    f.add(f.v, 0.0, 4.0, Some(f.a));
    let later = f.add(f.v, 4.0, 4.0, Some(f.a));
    let new = f.insert(f.v, 2.0, 2.0, Some(f.a), false).unwrap();
    assert_eq!(new.len(), 2);
    assert_eq!(f.layout(f.v), [(0.0, 2.0), (2.0, 4.0), (4.0, 6.0), (6.0, 10.0)]);
    assert_eq!(f.layout(f.a), f.layout(f.v));
    // Les moitiés droites du premier couple restent liées entre elles, et pas aux gauches.
    let p = f.ed.project();
    let (rv, ra) = (&p.main().tracks[0].clips[2], &p.main().tracks[1].clips[2]);
    assert!(rv.link.is_some() && rv.link == ra.link);
    assert_ne!(rv.link, p.main().tracks[0].clips[0].link);
    assert_eq!(p.clip(later[0]).unwrap().link, p.clip(later[1]).unwrap().link);
    // Insérer l'image seule : son clip son lié resterait en place, c'est refusé.
    let e = f.insert(f.v, 0.0, 1.0, None, false).unwrap_err();
    assert!(e.0.contains("lié"), "{e}");
    f.insert(f.v, 0.0, 1.0, None, true).unwrap();
    assert_eq!(f.layout(f.a)[0], (1.0, 3.0));
}

#[test]
fn ripple_commands_in_json() {
    let cmd: Command = serde_json::from_str(r#"{"type": "ripple_delete", "clip_id": 4}"#).unwrap();
    assert_eq!(cmd, Command::RippleDelete { clip_id: 4, all_tracks: false });
    let cmd: Command = serde_json::from_str(
        r#"{"type": "insert_clip", "track_id": 2, "generator": "text", "start": 1, "all_tracks": true}"#,
    )
    .unwrap();
    assert!(matches!(cmd, Command::InsertClip { all_tracks: true, generator: Some(Generator::Text), .. }));
}
