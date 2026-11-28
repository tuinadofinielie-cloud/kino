//! Retirer des plages de temps de toute la séquence (silences, montage par le texte) : étape 7.2.

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn range(a: f64, b: f64) -> TimeRange {
    TimeRange { start: secs(a), end: secs(b) }
}

/// Une piste vidéo et une piste audio, un rush de 60 s posé de 0 à 20 s avec son son lié.
struct F {
    ed: Editor,
    v: Id,
    a: Id,
    clip: Id,
}

fn fixture() -> F {
    let mut ed = Editor::new(Project::new("plages"));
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
    let clip = ed
        .apply(Command::AddClip {
            track_id: v,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: secs(0.0),
            source_in: None,
            duration: Some(secs(20.0)),
            audio_track_id: Some(a),
        })
        .unwrap()[0];
    F { ed, v, a, clip }
}

fn track(ed: &Editor, id: Id) -> &Track {
    ed.project().main().tracks.iter().find(|t| t.id == id).unwrap()
}

/// (début, fin, début dans la source) de chaque clip de la piste, en secondes.
fn layout(ed: &Editor, id: Id) -> Vec<(f64, f64, f64)> {
    track(ed, id).clips.iter().map(|c| (c.start.as_secs(), c.end().as_secs(), c.source_in.as_secs())).collect()
}

fn remove(ed: &mut Editor, ranges: Vec<TimeRange>) -> Result<Vec<Id>, EditError> {
    ed.apply(Command::RemoveRanges { sequence_id: None, ranges })
}

#[test]
fn les_plages_disparaissent_et_la_suite_recule_image_et_son_ensemble() {
    let mut f = fixture();
    remove(&mut f.ed, vec![range(12.0, 15.0), range(4.0, 6.0)]).unwrap();
    let expected = [(0.0, 4.0, 0.0), (4.0, 10.0, 6.0), (10.0, 15.0, 15.0)];
    assert_eq!(layout(&f.ed, f.v), expected);
    assert_eq!(layout(&f.ed, f.a), expected, "le son suit l'image");
    // Chaque morceau d'image reste lié à son morceau de son.
    let (v, a) = (&track(&f.ed, f.v).clips, &track(&f.ed, f.a).clips);
    for (cv, ca) in v.iter().zip(a) {
        assert!(cv.link.is_some() && cv.link == ca.link, "{:?} {:?}", cv.link, ca.link);
    }
    assert_eq!(v.iter().filter_map(|c| c.link).collect::<std::collections::BTreeSet<_>>().len(), 3);
    // Un seul Ctrl+Z.
    assert!(f.ed.undo());
    assert_eq!(layout(&f.ed, f.v), [(0.0, 20.0, 0.0)]);
    assert_eq!(f.ed.project().clip(f.clip).unwrap().duration, secs(20.0));
}

#[test]
fn plages_qui_se_chevauchent_reunies_et_alignees_sur_les_images() {
    let mut f = fixture();
    // 25 i/s : 2,01 s tombe sur 2,0 s, 3,99 s sur 4,0 s.
    remove(&mut f.ed, vec![range(2.01, 3.0), range(2.5, 3.99), range(3.99, 5.0)]).unwrap();
    assert_eq!(layout(&f.ed, f.v), [(0.0, 2.0, 0.0), (2.0, 17.0, 5.0)]);
}

#[test]
fn une_plage_au_debut_ou_au_bout_et_au_dela_de_la_fin() {
    let mut f = fixture();
    remove(&mut f.ed, vec![range(0.0, 1.0), range(18.0, 30.0)]).unwrap();
    assert_eq!(layout(&f.ed, f.v), [(0.0, 17.0, 1.0)]);
}

#[test]
fn les_reperes_suivent() {
    let mut f = fixture();
    for t in [1.0, 5.0, 9.0] {
        f.ed.apply(Command::AddMarker {
            sequence_id: None,
            clip_id: None,
            time: secs(t),
            duration: Time::ZERO,
            name: String::new(),
            note: String::new(),
            color: MarkerColor::default(),
        })
        .unwrap();
    }
    remove(&mut f.ed, vec![range(4.0, 6.0)]).unwrap();
    let times: Vec<f64> = f.ed.project().main().markers.iter().map(|m| m.time.as_secs()).collect();
    assert_eq!(times, [1.0, 4.0, 7.0], "le repère dans la plage va au bord, celui d'après recule");
}

#[test]
fn refus() {
    let mut f = fixture();
    assert!(remove(&mut f.ed, vec![]).unwrap_err().0.contains("aucune plage"));
    assert!(remove(&mut f.ed, vec![range(3.0, 3.0)]).unwrap_err().0.contains("invalide"));
    assert!(remove(&mut f.ed, vec![range(-1.0, 3.0)]).unwrap_err().0.contains("invalide"));
    // Moins d'une image après alignement.
    assert!(remove(&mut f.ed, vec![range(3.0, 3.01)]).unwrap_err().0.contains("aucune plage"));
    // Une piste verrouillée qui a du contenu après la plage se désynchroniserait.
    f.ed.apply(Command::SetTrackFlags { track_id: f.a, muted: None, locked: Some(true) }).unwrap();
    let e = remove(&mut f.ed, vec![range(3.0, 4.0)]).unwrap_err().0;
    assert!(e.contains("verrouillée"), "{e}");
    assert_eq!(layout(&f.ed, f.v), [(0.0, 20.0, 0.0)], "rien n'a changé");
}

#[test]
fn par_json_comme_un_agent() {
    let mut f = fixture();
    let cmd: Command = serde_json::from_value(serde_json::json!({
        "type": "remove_ranges",
        "ranges": [{ "start": 1.0, "end": 2.0 }],
    }))
    .unwrap();
    assert_eq!(cmd.name(), "remove_ranges");
    f.ed.apply(cmd).unwrap();
    assert_eq!(layout(&f.ed, f.v), [(0.0, 1.0, 0.0), (1.0, 19.0, 2.0)]);
}
