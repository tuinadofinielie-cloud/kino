//! Chemins des médias relatifs au projet, et `relink_media`.

use kino_core::*;
use std::path::{Path, PathBuf};

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Dossier temporaire propre à un test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kino-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn import(ed: &mut Editor, path: &Path, has_audio: Option<bool>) -> Id {
    ed.apply(Command::ImportMedia {
        path: path.to_string_lossy().into_owned(),
        kind: MediaKind::Video,
        duration: Some(secs(10.0)),
        width: Some(1920),
        height: Some(1080),
        fps: None,
        has_audio,
    })
    .unwrap()[0]
}

#[test]
fn media_inside_the_project_folder_are_saved_relative() {
    let dir = scratch("chemins");
    let inside = dir.join("rushes").join("a.mp4");
    let outside = std::env::temp_dir().join("ailleurs").join("b.mp4");
    let mut ed = Editor::new(Project::new("chemins"));
    let a = import(&mut ed, &inside, None);
    let b = import(&mut ed, &outside, None);
    let file = dir.join("projet.kino");
    ed.save(&file).unwrap();

    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"path\": \"rushes/a.mp4\""), "{text}");
    assert!(!text.contains("\"path\": \"ailleurs"), "{text}");

    let loaded = Editor::load(&file).unwrap();
    assert_eq!(loaded.project().media(a).unwrap().path, inside.to_string_lossy());
    assert_eq!(loaded.project().media(b).unwrap().path, outside.to_string_lossy());

    // Le dossier déplacé ailleurs : le média relatif suit, l'autre ne bouge pas.
    let moved = scratch("chemins-deplace");
    std::fs::copy(&file, moved.join("projet.kino")).unwrap();
    let loaded = Editor::load(&moved.join("projet.kino")).unwrap();
    assert_eq!(loaded.project().media(a).unwrap().path, moved.join("rushes").join("a.mp4").to_string_lossy());
    assert_eq!(loaded.project().media(b).unwrap().path, outside.to_string_lossy());
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&moved).unwrap();
}

#[test]
fn relink_points_to_the_new_file() {
    let mut ed = Editor::new(Project::new("relink"));
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let a = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let media = import(&mut ed, Path::new("C:/vieux/a.mp4"), Some(true));
    ed.apply(Command::AddClip {
        track_id: v,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: Some(secs(2.0)),
        duration: Some(secs(6.0)),
        audio_track_id: Some(a),
    })
    .unwrap();
    let relink = |path: &str, duration: Option<f64>, has_audio: Option<bool>| Command::RelinkMedia {
        media_id: media,
        path: path.into(),
        duration: duration.map(secs),
        width: None,
        height: None,
        fps: None,
        has_audio,
    };

    // Plus court que ce que les clips utilisent (2 s + 6 s) : refusé.
    let e = ed.apply(relink("D:/neuf/a.mp4", Some(7.0), None)).unwrap_err();
    assert!(e.0.contains("ne convient pas au clip") && e.0.contains("dépasse"), "{e}");
    // Sans son alors qu'un clip est sur une piste audio : refusé.
    let e = ed.apply(relink("D:/neuf/a.mp4", None, Some(false))).unwrap_err();
    assert!(e.0.contains("pas de son"), "{e}");
    assert!(ed.apply(relink("  ", None, None)).is_err());
    assert!(ed
        .apply(Command::RelinkMedia {
            media_id: 999,
            path: "x.mp4".into(),
            duration: None,
            width: None,
            height: None,
            fps: None,
            has_audio: None,
        })
        .is_err());
    // Seule la largeur : les dimensions vont ensemble.
    let e = ed
        .apply(Command::RelinkMedia {
            media_id: media,
            path: "D:/neuf/a.mp4".into(),
            duration: None,
            width: Some(1280),
            height: None,
            fps: None,
            has_audio: None,
        })
        .unwrap_err();
    assert!(e.0.contains("ensemble"), "{e}");

    ed.apply(relink("D:/neuf/a.mp4", Some(8.0), None)).unwrap();
    let m = ed.project().media(media).unwrap();
    assert_eq!(
        (m.path.as_str(), m.duration, m.width, m.has_audio),
        ("D:/neuf/a.mp4", Some(secs(8.0)), Some(1920), Some(true))
    );

    let cmd: Command = serde_json::from_str(r#"{"type": "relink_media", "media_id": 3, "path": "b.mp4"}"#).unwrap();
    assert!(matches!(cmd, Command::RelinkMedia { media_id: 3, duration: None, .. }));
}
