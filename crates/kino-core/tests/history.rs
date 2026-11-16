//! L'historique : chaque étape garde son auteur et ses commandes, suit
//! l'annulation et le rétablissement, et on peut y revenir d'un coup.

use kino_core::*;

fn track(kind: TrackKind) -> Command {
    Command::AddTrack { sequence_id: None, kind, name: None }
}

fn tracks(ed: &Editor) -> usize {
    ed.project().main().tracks.len()
}

#[test]
fn each_step_keeps_its_author_and_commands() {
    let mut ed = Editor::new(Project::new("h"));
    ed.apply(track(TrackKind::Video)).unwrap();
    ed.apply_batch_as(&[track(TrackKind::Video), track(TrackKind::Video), track(TrackKind::Audio)], "claude-code")
        .unwrap();
    let history = ed.history();
    assert_eq!(history.done.len(), 2);
    assert_eq!(history.done[0], Step { author: USER.into(), commands: vec!["add_track"] });
    assert_eq!(history.done[1].author, "claude-code");
    assert_eq!(history.done[1].summary(), "add_track ×3");
    assert!(history.undone.is_empty());
    // Un lot refusé n'entre pas dans l'historique.
    assert!(ed.apply_batch_as(&[Command::RemoveTrack { track_id: 999 }], "codex").is_err());
    assert_eq!(ed.history().done.len(), 2);
}

#[test]
fn undo_and_redo_move_steps_between_done_and_undone() {
    let mut ed = Editor::new(Project::new("h"));
    for author in ["a", "b", "c"] {
        ed.apply_batch_as(&[track(TrackKind::Video)], author).unwrap();
    }
    ed.undo();
    ed.undo();
    let history = ed.history();
    let names = |steps: &[Step]| steps.iter().map(|s| s.author.clone()).collect::<Vec<_>>();
    assert_eq!(names(&history.done), ["a"]);
    // La prochaine à rétablir d'abord.
    assert_eq!(names(&history.undone), ["b", "c"]);
    ed.redo();
    assert_eq!(names(&ed.history().done), ["a", "b"]);
    assert_eq!(names(&ed.history().undone), ["c"]);
    // Un nouveau geste efface ce qu'on pouvait rétablir.
    ed.apply(track(TrackKind::Audio)).unwrap();
    assert_eq!(names(&ed.history().done), ["a", "b", USER]);
    assert!(ed.history().undone.is_empty());
}

#[test]
fn go_to_jumps_to_any_step() {
    let mut ed = Editor::new(Project::new("h"));
    for _ in 0..4 {
        ed.apply(track(TrackKind::Video)).unwrap();
    }
    assert!(ed.go_to(1));
    assert_eq!(tracks(&ed), 1);
    assert_eq!((ed.history().done.len(), ed.history().undone.len()), (1, 3));
    assert!(ed.go_to(3));
    assert_eq!(tracks(&ed), 3);
    assert!(ed.go_to(0));
    assert_eq!(tracks(&ed), 0);
    assert!(ed.go_to(4));
    assert_eq!(tracks(&ed), 4);
    assert!(!ed.go_to(5), "hors de l'historique");
    assert_eq!(tracks(&ed), 4);
}

#[test]
fn the_limit_drops_the_oldest_steps_with_their_authors() {
    let mut ed = Editor::new(Project::new("h"));
    for i in 0..UNDO_LIMIT + 3 {
        ed.apply_batch_as(&[track(TrackKind::Video)], &format!("agent-{i}")).unwrap();
    }
    let history = ed.history();
    assert_eq!(history.done.len(), UNDO_LIMIT);
    assert_eq!(history.done[0].author, "agent-3");
    // Au plafond, aller au-delà est refusé sans boucler.
    ed.undo();
    assert!(!ed.go_to(UNDO_LIMIT + 1));
    assert!(ed.go_to(UNDO_LIMIT));
    assert_eq!(tracks(&ed), UNDO_LIMIT + 3);
}

#[test]
fn the_name_of_each_command_is_its_json_type() {
    let commands = vec![
        track(TrackKind::Video),
        Command::RemoveTrack { track_id: 1 },
        Command::SplitClip { clip_id: 3, at: Time::ZERO },
    ];
    for cmd in commands {
        let json = serde_json::to_value(&cmd).unwrap();
        assert_eq!(json["type"], cmd.name(), "{cmd:?}");
    }
}
