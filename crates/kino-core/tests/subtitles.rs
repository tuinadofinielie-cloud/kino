//! Sous-titres SRT : lecture tolérante, écriture, et la commande qui les pose
//! en clips de texte (calés sur les images, un seul Ctrl+Z).

use kino_core::*;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn cue(start: f64, end: f64, text: &str) -> Cue {
    Cue { start: secs(start), end: secs(end), text: text.into() }
}

const SAMPLE: &str = "\u{feff}1\r\n00:00:01,000 --> 00:00:03,500\r\nBonjour à tous.\r\n\r\n2\r\n00:00:04,250 --> 00:00:06,000 X1:10 X2:20\r\n<i>Deux</i> lignes\r\n{\\an8}et une autre\r\n\r\n\r\n00:01:02.5 --> 00:01:03,000\r\nsans numéro, point décimal\r\n";

#[test]
fn a_real_world_srt_is_read() {
    let cues = parse_srt(SAMPLE).unwrap();
    assert_eq!(
        cues,
        vec![
            cue(1.0, 3.5, "Bonjour à tous."),
            cue(4.25, 6.0, "Deux lignes\net une autre"),
            cue(62.5, 63.0, "sans numéro, point décimal"),
        ]
    );
}

#[test]
fn broken_files_say_where() {
    let e = parse_srt("1\n00:00:01,000 -> 00:00:02,000\nflèche courte\n").unwrap_err();
    assert!(e.contains("ligne 1") || e.contains("ligne 2"), "{e}");
    let e = parse_srt("1\n00:00:0a,000 --> 00:00:02,000\ntexte\n").unwrap_err();
    assert!(e.contains("ligne 2") && e.contains("illisibles"), "{e}");
    let e = parse_srt("1\n00:00:05,000 --> 00:00:02,000\ntexte\n").unwrap_err();
    assert!(e.contains("avant le début"), "{e}");
    assert!(parse_srt("").unwrap().is_empty());
}

#[test]
fn written_srt_reads_back_the_same() {
    let cues = vec![cue(0.0, 1.25, "Un"), cue(3_725.042, 3_727.0, "Deux\nlignes")];
    let text = write_srt(&cues);
    assert!(
        text.starts_with("1\r\n00:00:00,000 --> 00:00:01,250\r\nUn\r\n\r\n2\r\n01:02:05,042 --> 01:02:07,000\r\n"),
        "{text}"
    );
    assert_eq!(parse_srt(&text).unwrap(), cues);
}

fn editor() -> Editor {
    Editor::new(Project::new("sous-titres"))
}

fn text(project: &Project, clip: Id) -> String {
    match project.clip(clip).unwrap().prop("text", Time::ZERO) {
        Some(Value::Text(t)) => t,
        other => panic!("{other:?}"),
    }
}

#[test]
fn cues_become_text_clips_on_a_new_track_in_one_step() {
    let mut ed = editor();
    let cues = vec![cue(1.01, 2.0, "Un"), cue(1.5, 3.0, "Deux"), cue(3.0, 3.001, "Trois"), cue(3.0, 3.5, "bis")];
    let ids =
        ed.apply(Command::AddSubtitles { sequence_id: None, track_id: None, cues, style: Default::default() }).unwrap();
    let p = ed.project();
    let track = &p.main().tracks[0];
    assert_eq!((ids[0], track.name.as_str(), track.kind), (track.id, "Sous-titres", TrackKind::Video));
    assert_eq!(ids.len(), 4);
    let clips: Vec<_> = ids[1..].iter().map(|&id| p.clip(id).unwrap().clone()).collect();
    // Calés sur les images (30 i/s) ; le premier raccourci jusqu'au deuxième ; « Trois » et « bis » réunis.
    assert_eq!((clips[0].start, clips[0].end()), (secs(1.0), secs(1.5)));
    assert_eq!((clips[1].start, clips[1].end()), (secs(1.5), secs(3.0)));
    assert_eq!((clips[2].start, clips[2].end()), (secs(3.0), secs(3.5)));
    assert_eq!(text(p, ids[3]), "Trois\nbis");
    // Style par défaut : en bas, 5 % de la hauteur, cerné de noir.
    let c = &clips[0];
    assert_eq!(c.prop("font_size", Time::ZERO), Some(Value::Number(54.0)));
    assert_eq!(c.prop("position", Time::ZERO), Some(Value::Point(Point { x: 0.0, y: 432.0 })));
    assert!(matches!(c.prop("outline_width", Time::ZERO), Some(Value::Number(w)) if w > 0.0));
    // Relus pour l'export : les mêmes répliques, calées.
    let back = cues_of_track(p, track.id).unwrap();
    assert_eq!(back[1], Cue { start: secs(1.5), end: secs(3.0), text: "Deux".into() });
    assert!(ed.undo());
    assert!(ed.project().main().tracks.is_empty());
}

#[test]
fn style_and_track_can_be_given_and_mistakes_are_refused() {
    let mut ed = editor();
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let a = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let style = [
        ("font_size".to_string(), Value::Number(80.0)),
        ("color".into(), Value::Color(Color { r: 1.0, g: 1.0, b: 0.0, a: 1.0 })),
    ];
    let ids = ed
        .apply(Command::AddSubtitles {
            sequence_id: None,
            track_id: Some(v),
            cues: vec![cue(0.0, 1.0, "Jaune")],
            style: style.into(),
        })
        .unwrap();
    assert_eq!(ids[0], v);
    assert_eq!(ed.project().clip(ids[1]).unwrap().prop("font_size", Time::ZERO), Some(Value::Number(80.0)));
    let add = |track_id, cues: Vec<Cue>, style: Vec<(String, Value)>| Command::AddSubtitles {
        sequence_id: None,
        track_id,
        cues,
        style: style.into_iter().collect(),
    };
    let e = ed.apply(add(Some(a), vec![cue(0.0, 1.0, "x")], vec![])).unwrap_err();
    assert!(e.to_string().contains("piste vidéo"), "{e}");
    // La place est prise par « Jaune ».
    assert!(ed.apply(add(Some(v), vec![cue(0.5, 2.0, "x")], vec![])).is_err());
    assert!(ed.apply(add(None, vec![], vec![])).unwrap_err().to_string().contains("aucune"));
    assert!(ed.apply(add(None, vec![cue(2.0, 1.0, "x")], vec![])).is_err());
    let e = ed.apply(add(None, vec![cue(0.0, 1.0, "x")], vec![("font_size".into(), Value::Number(-3.0))])).unwrap_err();
    assert!(e.to_string().contains("font_size"), "{e}");
    // Rien n'a bougé après ces refus : deux pistes, un clip.
    assert_eq!(ed.project().main().tracks.len(), 2);
}
