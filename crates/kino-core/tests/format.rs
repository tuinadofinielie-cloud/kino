//! Les anciens fichiers `.kino` doivent toujours s'ouvrir. Les fichiers de
//! `tests/projets/` ont été écrits par les vraies anciennes versions du
//! programme : on ne les modifie jamais, on en ajoute à chaque changement de format.

use kino_core::*;
use std::path::PathBuf;

fn old_project(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/projets").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} : {e}", path.display()))
}

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

#[test]
fn v1_project_opens_with_everything_in_place() {
    // Écrit par kino-mcp v0.1 : 3 médias, 3 pistes, coupe, effets, images clés.
    let p = Project::from_json(&old_project("v1-montage.kino")).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.name, "v1");
    assert_eq!(p.media.len(), 3);
    assert_eq!(p.media(1).unwrap().duration, Some(secs(12.5)));

    // Les pistes et les réglages sont devenus la séquence principale.
    assert_eq!(p.sequences.len(), 1);
    let seq = p.main();
    assert_eq!((seq.settings.width, seq.settings.height, seq.settings.fps), (1920, 1080, Fps::new(30, 1)));
    let names: Vec<&str> = seq.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["V1", "Titres", "A1"]);
    assert!(seq.tracks[2].muted);
    assert_eq!(seq.tracks[0].clips.len(), 2, "le clip coupé en deux");
    assert_eq!(seq.duration(), secs(12.5));

    let left = p.clip(7).unwrap();
    assert_eq!((left.start, left.duration, left.source_in), (secs(0.0), secs(5.0), secs(0.0)));
    let radius = &left.effects[0].params["radius"];
    assert_eq!(radius.sample(secs(1.0)), Value::Number(6.0));
    assert_eq!(radius.sample(secs(2.0)), Value::Number(12.0));
    let music = &seq.tracks[2].clips[0];
    assert_eq!((music.source_in, music.duration), (secs(2.0), secs(12.5)));
}

#[test]
fn migrated_project_can_be_edited_and_saved_again() {
    let mut ed = Editor::new(Project::from_json(&old_project("v1-montage.kino")).unwrap());
    // Les nouveaux identifiants ne heurtent pas les anciens.
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let seq_id = ed.project().main().id;
    let all_ids: Vec<Id> = ed
        .project()
        .main()
        .tracks
        .iter()
        .flat_map(|t| std::iter::once(t.id).chain(t.clips.iter().map(|c| c.id)))
        .chain(ed.project().media.iter().map(|m| m.id))
        .collect();
    assert!(!all_ids.contains(&seq_id), "l'identifiant de la séquence est neuf");
    assert_eq!(all_ids.iter().filter(|&&id| id == track).count(), 1);

    let saved = ed.project().to_json();
    assert_eq!(&Project::from_json(&saved).unwrap(), ed.project());
}

#[test]
fn project_from_milestone_1_keeps_media_analysis() {
    let p = Project::from_json(&old_project("v1-jalon1.kino")).unwrap();
    let video = p.media(1).unwrap();
    assert_eq!(
        (video.width, video.height, video.fps, video.has_audio),
        (Some(320), Some(240), Some(Fps::new(25, 1)), Some(true))
    );
    assert_eq!(p.main().tracks.len(), 1);
}

#[test]
fn newer_or_broken_files_are_refused_with_a_message() {
    let newer = r#"{ "format_version": 999, "name": "futur", "media": [], "sequences": [], "next_id": 1 }"#;
    let e = Project::from_json(newer).unwrap_err();
    assert!(e.0.contains("plus récente"), "{e}");
    assert!(Project::from_json("pas du json").is_err());
    assert!(Project::from_json("[1, 2]").is_err());
    let empty =
        format!(r#"{{ "format_version": {FORMAT_VERSION}, "name": "x", "media": [], "sequences": [], "next_id": 1 }}"#);
    assert!(Project::from_json(&empty).unwrap_err().0.contains("séquence"));
}

#[test]
fn load_reports_bad_file_as_io_error() {
    let path = std::env::temp_dir().join(format!("kino-test-format-{}.kino", std::process::id()));
    std::fs::write(&path, r#"{ "format_version": 999 }"#).unwrap();
    let e = Editor::load(&path).err().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(e.to_string().contains("plus récente"), "{e}");
}
