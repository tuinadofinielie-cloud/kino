use kino_core::*;
use std::collections::BTreeMap;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Import sans les informations d'analyse (comme un appelant qui ne lit pas le fichier).
fn import(path: &str, kind: MediaKind, duration: Option<f64>) -> Command {
    Command::ImportMedia {
        path: path.into(),
        kind,
        duration: duration.map(secs),
        width: None,
        height: None,
        fps: None,
        has_audio: None,
    }
}

/// Projet avec une piste vidéo, un média de 10 s et un clip posé à 0.
fn setup() -> (Editor, Id, Id, Id) {
    let mut ed = Editor::new(Project::new("test"));
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed.apply(import("a.mp4", MediaKind::Video, Some(10.0))).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(0.0),
            source_in: None,
            duration: None,
        })
        .unwrap()[0];
    (ed, track, media, clip)
}

#[test]
fn time_roundtrip_and_snapping() {
    let ntsc = Fps::new(30000, 1001);
    for frames in [0, 1, 17, 1799, 107_892] {
        let t = ntsc.frames_to_time(frames);
        assert_eq!(Time::from_secs(t.as_secs()), t, "aller-retour en secondes");
        assert_eq!(ntsc.snap(t), t);
        assert_eq!(ntsc.snap(Time(t.0 + 1000)), t);
    }
    let fps = Fps::new(30, 1);
    assert_eq!(fps.snap(secs(1.02)), secs(1.0 + 1.0 / 30.0));
    assert_eq!(fps.snap_down(secs(1.03)), secs(1.0));
}

#[test]
fn default_clip_covers_whole_media() {
    let (ed, _, _, clip) = setup();
    let c = ed.project().clip(clip).unwrap();
    assert_eq!((c.start, c.duration, c.source_in), (secs(0.0), secs(10.0), secs(0.0)));
    assert_eq!(ed.project().main().duration(), secs(10.0));
}

#[test]
fn overlap_is_rejected_and_project_untouched() {
    let (mut ed, track, media, _) = setup();
    let before = ed.project().clone();
    let e = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(9.0),
            source_in: None,
            duration: Some(secs(2.0)),
        })
        .unwrap_err();
    assert!(e.0.contains("chevauchement"), "{e}");
    assert_eq!(ed.project(), &before);
    // Juste après la fin : accepté.
    ed.apply(Command::AddClip {
        track_id: track,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        audio_track_id: None,
        start: secs(10.0),
        source_in: None,
        duration: Some(secs(2.0)),
    })
    .unwrap();
}

#[test]
fn clip_cannot_exceed_source() {
    let (mut ed, track, media, _) = setup();
    let e = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(20.0),
            source_in: Some(secs(8.0)),
            duration: Some(secs(5.0)),
        })
        .unwrap_err();
    assert!(e.0.contains("dépasse"), "{e}");
}

#[test]
fn split_then_undo_redo() {
    let (mut ed, track, _, clip) = setup();
    let before = ed.project().clone();
    let right = ed.apply(Command::SplitClip { clip_id: clip, at: secs(4.0) }).unwrap()[0];
    let after = ed.project().clone();

    let l = after.clip(clip).unwrap();
    let r = after.clip(right).unwrap();
    assert_eq!((l.start, l.duration, l.source_in), (secs(0.0), secs(4.0), secs(0.0)));
    assert_eq!((r.start, r.duration, r.source_in), (secs(4.0), secs(6.0), secs(4.0)));
    assert_eq!(after.main().tracks.iter().find(|t| t.id == track).unwrap().clips.len(), 2);

    assert!(ed.undo());
    assert_eq!(ed.project(), &before);
    assert!(ed.redo());
    assert_eq!(ed.project(), &after);
    assert!(!ed.redo());
}

#[test]
fn split_outside_clip_is_rejected() {
    let (mut ed, _, _, clip) = setup();
    assert!(ed.apply(Command::SplitClip { clip_id: clip, at: secs(0.0) }).is_err());
    assert!(ed.apply(Command::SplitClip { clip_id: clip, at: secs(10.0) }).is_err());
}

#[test]
fn trim_left_advances_source() {
    let (mut ed, _, _, clip) = setup();
    ed.apply(Command::TrimClip { clip_id: clip, start: Some(secs(2.0)), end: Some(secs(7.0)) }).unwrap();
    let c = ed.project().clip(clip).unwrap();
    assert_eq!((c.start, c.duration, c.source_in), (secs(2.0), secs(5.0), secs(2.0)));
    // Impossible d'étirer avant le début du média.
    ed.apply(Command::MoveClip { clip_id: clip, track_id: None, start: secs(5.0) }).unwrap();
    ed.apply(Command::TrimClip { clip_id: clip, start: Some(secs(3.0)), end: None }).unwrap();
    assert!(ed.apply(Command::TrimClip { clip_id: clip, start: Some(secs(1.0)), end: None }).is_err());
}

#[test]
fn move_between_tracks_checks_kind_and_overlap() {
    let (mut ed, _, media, clip) = setup();
    let v2 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let audio = ed.apply(import("s.wav", MediaKind::Audio, Some(3.0))).unwrap()[0];
    assert!(ed
        .apply(Command::AddClip {
            track_id: v2,
            media_id: Some(audio),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(0.0),
            source_in: None,
            duration: None
        })
        .is_err());
    ed.apply(Command::MoveClip { clip_id: clip, track_id: Some(v2), start: secs(1.0) }).unwrap();
    let p = ed.project().main();
    assert!(p.tracks[0].clips.is_empty());
    assert_eq!(p.tracks[1].clips[0].start, secs(1.0));
    let _ = media;
}

#[test]
fn locked_track_refuses_edits() {
    let (mut ed, track, _, clip) = setup();
    ed.apply(Command::SetTrackFlags { track_id: track, muted: None, locked: Some(true) }).unwrap();
    assert!(ed.apply(Command::RemoveClip { clip_id: clip }).is_err());
    assert!(ed.apply(Command::SplitClip { clip_id: clip, at: secs(4.0) }).is_err());
    ed.apply(Command::SetTrackFlags { track_id: track, muted: None, locked: Some(false) }).unwrap();
    ed.apply(Command::RemoveClip { clip_id: clip }).unwrap();
}

#[test]
fn keyframes_interpolate_and_follow_split() {
    let (mut ed, _, _, clip) = setup();
    let fx = ed
        .apply(Command::AddEffect {
            clip_id: clip,
            kind: "gaussian_blur".into(),
            params: BTreeMap::from([("radius".to_string(), Value::Number(0.0))]),
        })
        .unwrap()[0];
    for (t, v) in [(2.0, 0.0), (6.0, 20.0)] {
        ed.apply(Command::SetKeyframe {
            effect_id: fx,
            param: "radius".into(),
            time: secs(t),
            value: Value::Number(v),
            interp: Interp::Linear,
        })
        .unwrap();
    }
    let radius = |ed: &Editor, id: Id, t: f64| {
        ed.project().effect(id).unwrap().params["radius"].sample(secs(t)).as_number().unwrap()
    };
    assert_eq!(radius(&ed, fx, 0.0), 0.0);
    assert_eq!(radius(&ed, fx, 4.0), 10.0);
    assert_eq!(radius(&ed, fx, 9.0), 20.0);

    // Après une coupe à 4 s, la moitié droite continue la même animation.
    let right = ed.apply(Command::SplitClip { clip_id: clip, at: secs(4.0) }).unwrap()[0];
    let fx_right = ed.project().clip(right).unwrap().effects[0].id;
    assert_ne!(fx_right, fx);
    assert_eq!(radius(&ed, fx_right, 0.0), 10.0);
    assert_eq!(radius(&ed, fx_right, 2.0), 20.0);

    // Hors du clip : refusé.
    assert!(ed
        .apply(Command::SetKeyframe {
            effect_id: fx,
            param: "radius".into(),
            time: secs(5.0),
            value: Value::Number(1.0),
            interp: Interp::Hold
        })
        .is_err());
}

#[test]
fn batch_is_atomic_and_one_undo_step() {
    let (mut ed, track, media, clip) = setup();
    let before = ed.project().clone();
    let bad = [
        Command::SplitClip { clip_id: clip, at: secs(5.0) },
        Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(2.0),
            source_in: None,
            duration: Some(secs(1.0)),
        },
    ];
    let e = ed.apply_batch(&bad).unwrap_err();
    assert!(e.0.starts_with("commande n°2"), "{e}");
    assert_eq!(ed.project(), &before);

    let good = [Command::SplitClip { clip_id: clip, at: secs(5.0) }, Command::RemoveClip { clip_id: clip }];
    ed.apply_batch(&good).unwrap();
    assert_eq!(ed.project().main().tracks[0].clips.len(), 1);
    assert!(ed.undo());
    assert_eq!(ed.project(), &before);
}

#[test]
fn save_and_load_roundtrip() {
    let (mut ed, _, _, clip) = setup();
    let fx = ed.apply(Command::AddEffect { clip_id: clip, kind: "blur".into(), params: BTreeMap::new() }).unwrap()[0];
    ed.apply(Command::SetKeyframe {
        effect_id: fx,
        param: "r".into(),
        time: secs(1.0),
        value: Value::Number(3.5),
        interp: Interp::Smooth,
    })
    .unwrap();
    let path = std::env::temp_dir().join(format!("kino-test-{}.kino", std::process::id()));
    ed.save(&path).unwrap();
    let loaded = Editor::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    // Un chemin relatif en mémoire désigne le dossier courant ; relu, il est absolu.
    let mut expected = ed.project().clone();
    for media in &mut expected.media {
        media.path = std::path::absolute(&media.path).unwrap().to_string_lossy().into_owned();
    }
    assert_eq!(loaded.project(), &expected);
}

#[test]
fn commands_parse_from_json() {
    let cmd: Command = serde_json::from_str(r#"{"type":"split_clip","clip_id":3,"at":4.5}"#).unwrap();
    assert_eq!(cmd, Command::SplitClip { clip_id: 3, at: secs(4.5) });
}

/// Vidéo de 10 s analysée : 1920×1080, 25 i/s, avec ou sans son.
fn analysed_video(has_audio: Option<bool>) -> Command {
    Command::ImportMedia {
        path: "b.mp4".into(),
        kind: MediaKind::Video,
        duration: Some(secs(10.0)),
        width: Some(1920),
        height: Some(1080),
        fps: Some(Fps::new(25, 1)),
        has_audio,
    }
}

#[test]
fn import_stores_analysis() {
    let mut ed = Editor::new(Project::new("test"));
    let id = ed.apply(analysed_video(Some(true))).unwrap()[0];
    let m = ed.project().media.iter().find(|m| m.id == id).unwrap();
    assert_eq!((m.width, m.height, m.fps, m.has_audio), (Some(1920), Some(1080), Some(Fps::new(25, 1)), Some(true)));
    // Un son a forcément du son, une image jamais, même si l'appelant ne le dit pas.
    let s = ed.apply(import("s.wav", MediaKind::Audio, Some(1.0))).unwrap()[0];
    let i = ed.apply(import("i.png", MediaKind::Image, None)).unwrap()[0];
    let has_audio = |id: Id| ed.project().media.iter().find(|m| m.id == id).unwrap().has_audio;
    assert_eq!((has_audio(s), has_audio(i)), (Some(true), Some(false)));
}

#[test]
fn import_rejects_inconsistent_analysis() {
    let mut ed = Editor::new(Project::new("test"));
    let video = |width, height, fps| Command::ImportMedia {
        path: "b.mp4".into(),
        kind: MediaKind::Video,
        duration: Some(secs(1.0)),
        width,
        height,
        fps,
        has_audio: None,
    };
    assert!(ed.apply(video(Some(0), Some(10), None)).is_err());
    assert!(ed.apply(video(Some(10), None, None)).is_err());
    assert!(ed.apply(video(None, None, Some(Fps::new(0, 1)))).is_err());
    let sound_with_size = Command::ImportMedia {
        path: "s.wav".into(),
        kind: MediaKind::Audio,
        duration: Some(secs(1.0)),
        width: Some(10),
        height: Some(10),
        fps: None,
        has_audio: None,
    };
    assert!(ed.apply(sound_with_size).is_err());
    let silent_sound = Command::ImportMedia {
        path: "s.wav".into(),
        kind: MediaKind::Audio,
        duration: Some(secs(1.0)),
        width: None,
        height: None,
        fps: None,
        has_audio: Some(false),
    };
    assert!(ed.apply(silent_sound).is_err());
    assert!(ed.project().media.is_empty());
}

#[test]
fn silent_video_refused_on_audio_track() {
    let mut ed = Editor::new(Project::new("test"));
    let v1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let a1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let silent = ed.apply(analysed_video(Some(false))).unwrap()[0];
    let add = |track_id, media_id, start: f64| Command::AddClip {
        track_id,
        media_id: Some(media_id),
        source_sequence_id: None,
        generator: None,
        audio_track_id: None,
        start: secs(start),
        source_in: None,
        duration: Some(secs(2.0)),
    };

    // add_clip : refusé sur la piste audio, accepté sur la piste vidéo.
    let e = ed.apply(add(a1, silent, 0.0)).unwrap_err();
    assert!(e.0.contains("pas de son"), "{e}");
    let clip = ed.apply(add(v1, silent, 0.0)).unwrap()[0];

    // move_clip : impossible de la descendre sur la piste audio.
    let before = ed.project().clone();
    let e = ed.apply(Command::MoveClip { clip_id: clip, track_id: Some(a1), start: secs(0.0) }).unwrap_err();
    assert!(e.0.contains("pas de son"), "{e}");
    assert_eq!(ed.project(), &before);

    // Avec du son, ou si on ne sait pas (ancien projet) : accepté.
    let with_sound = ed.apply(analysed_video(Some(true))).unwrap()[0];
    let unknown = ed.apply(analysed_video(None)).unwrap()[0];
    ed.apply(add(a1, with_sound, 0.0)).unwrap();
    ed.apply(add(a1, unknown, 5.0)).unwrap();
}

#[test]
fn sequences_are_independent_timelines() {
    let (mut ed, _, media, _) = setup();
    let main = ed.project().main().id;
    let seq = ed
        .apply(Command::AddSequence {
            name: Some("Générique".into()),
            width: Some(1080),
            height: Some(1920),
            fps: Some(Fps::new(25, 1)),
            sample_rate: None,
        })
        .unwrap()[0];
    let s = ed.project().sequence(seq).unwrap();
    // Ce qui n'est pas précisé vient de la séquence principale.
    assert_eq!(
        (s.settings.width, s.settings.height, s.settings.fps, s.settings.sample_rate),
        (1080, 1920, Fps::new(25, 1), 48_000)
    );

    // Une piste créée dans la nouvelle séquence ; sans `sequence_id`, c'est la principale.
    let track = ed.apply(Command::AddTrack { sequence_id: Some(seq), kind: TrackKind::Video, name: None }).unwrap()[0];
    ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap();
    assert_eq!(ed.project().sequence(seq).unwrap().tracks.len(), 1);
    assert_eq!(ed.project().sequence(main).unwrap().tracks.len(), 2);

    // Le clip s'aligne sur la grille de SA séquence (25 i/s, pas 30).
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            audio_track_id: None,
            start: secs(0.05),
            source_in: None,
            duration: Some(secs(1.0)),
        })
        .unwrap()[0];
    assert_eq!(ed.project().clip(clip).unwrap().start, secs(0.04));
    assert_eq!(ed.project().sequence(seq).unwrap().duration(), secs(1.04));
    assert_eq!(ed.project().main().duration(), secs(10.0));

    // Un clip ne passe pas d'une séquence à l'autre par un déplacement.
    let main_track = ed.project().main().tracks[0].id;
    let e = ed.apply(Command::MoveClip { clip_id: clip, track_id: Some(main_track), start: secs(20.0) }).unwrap_err();
    assert!(e.0.contains("autre séquence"), "{e}");
}

#[test]
fn sequence_settings_and_removal() {
    let (mut ed, _, _, _) = setup();
    let main = ed.project().main().id;
    let set = |fps, width| Command::SetSequence { sequence_id: main, name: None, width, height: None, fps };

    // Séquence remplie : la taille change, pas la cadence.
    ed.apply(set(None, Some(1280))).unwrap();
    assert_eq!(ed.project().main().settings.width, 1280);
    let e = ed.apply(set(Some(Fps::new(25, 1)), None)).unwrap_err();
    assert!(e.0.contains("cadence"), "{e}");
    assert!(ed.apply(set(None, Some(0))).is_err());
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: Some("Montage".into()),
        width: None,
        height: None,
        fps: None,
    })
    .unwrap();
    assert_eq!(ed.project().main().name, "Montage");

    // Séquence vide : la cadence change.
    let empty = ed
        .apply(Command::AddSequence { name: None, width: None, height: None, fps: None, sample_rate: None })
        .unwrap()[0];
    assert_eq!(ed.project().sequence(empty).unwrap().name, "Séquence 2");
    ed.apply(Command::SetSequence {
        sequence_id: empty,
        name: None,
        width: None,
        height: None,
        fps: Some(Fps::new(60, 1)),
    })
    .unwrap();

    // On peut supprimer une séquence, mais pas la dernière.
    ed.apply(Command::RemoveSequence { sequence_id: main }).unwrap();
    assert_eq!(ed.project().main().id, empty);
    let e = ed.apply(Command::RemoveSequence { sequence_id: empty }).unwrap_err();
    assert!(e.0.contains("au moins une"), "{e}");
    assert!(ed.undo());
    assert_eq!(ed.project().sequences.len(), 2);
}

#[test]
fn undo_history_is_capped() {
    let (mut ed, track, _, _) = setup();
    for i in 0..UNDO_LIMIT + 5 {
        ed.apply(Command::SetTrackFlags { track_id: track, muted: Some(i % 2 == 0), locked: None }).unwrap();
    }
    let mut undone = 0;
    while ed.undo() {
        undone += 1;
    }
    assert_eq!(undone, UNDO_LIMIT);
    // Rétablir fonctionne toujours sur toute la pile.
    let mut redone = 0;
    while ed.redo() {
        redone += 1;
    }
    assert_eq!(redone, UNDO_LIMIT);
}

#[test]
fn move_track_changes_the_stacking_order() {
    let mut ed = Editor::new(Project::new("pistes"));
    let ids: Vec<Id> = (0..3)
        .map(|_| ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0])
        .collect();
    let order = |ed: &Editor| ed.project().main().tracks.iter().map(|t| t.id).collect::<Vec<_>>();
    ed.apply(Command::MoveTrack { track_id: ids[2], index: 1 }).unwrap();
    assert_eq!(order(&ed), [ids[0], ids[2], ids[1]]);
    ed.apply(Command::MoveTrack { track_id: ids[0], index: 2 }).unwrap();
    assert_eq!(order(&ed), [ids[2], ids[1], ids[0]]);
    let e = ed.apply(Command::MoveTrack { track_id: ids[0], index: 3 }).unwrap_err().0;
    assert!(e.contains("place 3 impossible"), "{e}");
    ed.apply(Command::SetTrackFlags { track_id: ids[1], muted: None, locked: Some(true) }).unwrap();
    assert!(ed.apply(Command::MoveTrack { track_id: ids[1], index: 0 }).is_err(), "piste verrouillée");
    assert!(ed.undo());
    assert!(ed.undo());
    assert_eq!(order(&ed), [ids[0], ids[2], ids[1]]);
}
