//! Le fil propriétaire du projet : requêtes, événements, enregistrement,
//! sauvegarde automatique et récupération.

use kino_core::*;
use kino_session::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(5);

/// Dossier vide propre au test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kino-session-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn add_track() -> Command {
    Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }
}

fn next(session: &Session) -> Event {
    session.wait(WAIT).expect("pas de réponse du fil du projet")
}

fn changed(session: &Session) -> Snapshot {
    match next(session) {
        Event::Changed(s) => s,
        other => panic!("attendu Changed, reçu {other:?}"),
    }
}

#[test]
fn commands_produce_snapshots() {
    let (mut session, first) = Session::new(Project::new("essai"), None, Options::default());
    assert_eq!((first.revision, first.dirty, first.can_undo), (0, false, false));

    let tag = session.apply(vec![add_track(), add_track()]);
    match next(&session) {
        Event::Applied { tag: t, created } => assert_eq!((t, created.len()), (tag, 2)),
        other => panic!("{other:?}"),
    }
    let snap = changed(&session);
    assert_eq!((snap.revision, snap.dirty, snap.can_undo), (1, true, true));
    assert_eq!(snap.project.main().tracks.len(), 2);
    // L'instantané précédent n'a pas bougé : il est partagé, pas modifié.
    assert!(first.project.main().tracks.is_empty());

    // Refusée : un message, et pas de nouvel instantané.
    let bad = session.apply(vec![Command::RemoveTrack { track_id: 999 }]);
    match next(&session) {
        Event::Refused { tag, message } => assert!(tag == bad && !message.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(session.wait(Duration::from_millis(100)).is_none());
}

#[test]
fn undo_and_redo() {
    let (mut session, _) = Session::new(Project::new("essai"), None, Options::default());
    session.send(Request::Undo);
    assert!(matches!(next(&session), Event::Refused { tag: 0, .. }));
    session.apply(vec![add_track()]);
    next(&session);
    changed(&session);
    session.send(Request::Undo);
    let snap = changed(&session);
    assert!(snap.project.main().tracks.is_empty() && snap.can_redo && !snap.can_undo);
    assert_eq!(snap.revision, 2);
    session.send(Request::Redo);
    assert_eq!(changed(&session).project.main().tracks.len(), 1);
}

#[test]
fn saving() {
    let dir = folder("enregistrer");
    let (mut session, _) = Session::new(Project::new("essai"), None, Options::default());
    session.send(Request::Save);
    assert!(matches!(next(&session), Event::SaveFailed { .. }));

    session.apply(vec![add_track()]);
    next(&session);
    changed(&session);
    let path = dir.join("film.kino");
    session.send(Request::SaveAs(path.clone()));
    assert!(matches!(next(&session), Event::Saved { path: p } if p == path));
    let snap = changed(&session);
    assert!(!snap.dirty && snap.path.as_deref() == Some(path.as_path()));
    assert_eq!(Editor::load(&path).unwrap().project().main().tracks.len(), 1);

    // Ensuite, `Save` réécrit le même fichier.
    session.apply(vec![add_track()]);
    next(&session);
    assert!(changed(&session).dirty);
    session.send(Request::Save);
    next(&session);
    assert!(!changed(&session).dirty);
    assert_eq!(Editor::load(&path).unwrap().project().main().tracks.len(), 2);

    // Dossier introuvable : un message, rien d'autre.
    session.send(Request::SaveAs(dir.join("absent").join("x.kino")));
    assert!(matches!(next(&session), Event::SaveFailed { .. }));
    session.close();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn autosave_and_recovery() {
    let dir = folder("recuperation");
    let path = dir.join("film.kino");
    Editor::new(Project::new("film")).save(&path).unwrap();
    let options = || Options { autosave_every: Duration::from_millis(50), ..Options::default() };

    let (mut session, _) = Session::open(&path, options()).unwrap();
    assert!(recovery_for(&path).is_none());
    session.apply(vec![add_track()]);
    next(&session);
    changed(&session);
    // Après l'intervalle, le fichier de récupération apparaît.
    let recovery = recovery_path(&path);
    let deadline = std::time::Instant::now() + WAIT;
    while !recovery.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(recovery.exists(), "pas de fichier de récupération");
    assert_eq!(recovery_for(&path).as_deref(), Some(recovery.as_path()));

    // Plantage simulé : on oublie la session sans la fermer (le fil continue
    // à vivre jusqu'à la fin du test, mais on n'y touche plus).
    std::mem::forget(session);
    let (session, snap) = Session::recover(&path, options()).unwrap();
    assert_eq!(snap.project.main().tracks.len(), 1);
    assert!(snap.dirty, "un projet récupéré est à enregistrer");
    assert_eq!(snap.path.as_deref(), Some(path.as_path()));
    // Le projet d'origine n'a pas été touché.
    assert!(Editor::load(&path).unwrap().project().main().tracks.is_empty());

    // Enregistrer retire la récupération.
    session.send(Request::Save);
    assert!(matches!(next(&session), Event::Saved { .. }));
    assert!(!recovery.exists());
    session.close();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn closing_removes_the_recovery_file() {
    let dir = folder("fermeture");
    let untitled = dir.join("sans-nom.kino.recovery");
    let options = Options {
        autosave_every: Duration::from_millis(30),
        untitled_recovery: Some(untitled.clone()),
        ..Options::default()
    };
    let (mut session, _) = Session::new(Project::new("sans nom"), None, options);
    session.apply(vec![add_track()]);
    next(&session);
    let deadline = std::time::Instant::now() + WAIT;
    while !untitled.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(untitled.exists());
    session.close();
    assert!(!untitled.exists(), "fermeture voulue : plus de récupération");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_caller_is_notified() {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let options = Options {
        notify: Some(Box::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        })),
        ..Options::default()
    };
    let (mut session, _) = Session::new(Project::new("essai"), None, options);
    session.apply(vec![add_track()]);
    next(&session);
    changed(&session);
    // L'appel suit l'envoi des événements (ils sont là quand l'interface se réveille).
    let deadline = std::time::Instant::now() + WAIT;
    while count.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(count.load(Ordering::SeqCst), 1, "un appel par requête traitée");
    assert_eq!(session.poll().len(), 0);
}

#[test]
fn a_session_leaves_alone_a_recovery_it_did_not_write() {
    let dir = folder("pas-a-moi");
    let untitled = dir.join("sans-nom.kino.recovery");
    // Laissée par un plantage : un projet avec une piste.
    let mut crashed = Editor::new(Project::new("perdu"));
    crashed.apply(add_track()).unwrap();
    crashed.save(&untitled).unwrap();

    // Une session sans nom qui ne modifie rien se ferme sans y toucher.
    let options = || Options { untitled_recovery: Some(untitled.clone()), ..Options::default() };
    let (session, _) = Session::new(Project::new(""), None, options());
    session.close();
    assert!(untitled.exists(), "la copie d'un plantage ne doit pas disparaître");

    // Reprise : projet modifié, sans fichier, et la copie appartient à la session.
    let (session, snap) = Session::recover_untitled(&untitled, Options::default()).unwrap();
    assert_eq!(snap.project.name, "perdu");
    assert_eq!(snap.project.main().tracks.len(), 1);
    assert!(snap.dirty && snap.path.is_none());
    // L'enregistrer ailleurs la retire.
    let path = dir.join("retrouve.kino");
    session.send(Request::SaveAs(path.clone()));
    assert!(matches!(next(&session), Event::Saved { .. }));
    assert!(!untitled.exists());
    assert_eq!(Editor::load(&path).unwrap().project().main().tracks.len(), 1);
    session.close();

    // Une copie reprise puis fermée sans enregistrer disparaît aussi (fermeture voulue).
    crashed.save(&untitled).unwrap();
    let (session, _) = Session::recover_untitled(&untitled, Options::default()).unwrap();
    session.close();
    assert!(!untitled.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snapshots_carry_the_history_with_its_authors() {
    let (mut session, first) = Session::new(Project::new("auteurs"), None, Options::default());
    assert!(first.history.done.is_empty());
    session.apply(vec![add_track()]);
    next(&session);
    changed(&session);
    session.apply_as(vec![add_track(), add_track()], "claude-code");
    next(&session);
    let snap = changed(&session);
    let authors: Vec<&str> = snap.history.done.iter().map(|s| s.author.as_str()).collect();
    assert_eq!(authors, [USER, "claude-code"]);
    assert_eq!(snap.history.done[1].summary(), "add_track ×2");

    // Aller à une étape : un seul instantané, quel que soit le nombre d'étapes franchies.
    session.send(Request::GoTo(0));
    let snap = changed(&session);
    assert!(snap.project.main().tracks.is_empty());
    assert_eq!((snap.history.done.len(), snap.history.undone.len()), (0, 2));
    session.send(Request::GoTo(2));
    let snap = changed(&session);
    assert_eq!(snap.project.main().tracks.len(), 3);
    // Déjà là : rien ne se passe.
    session.send(Request::GoTo(2));
    assert!(session.wait(Duration::from_millis(100)).is_none());
    // Hors de l'historique : refusé.
    session.send(Request::GoTo(9));
    assert!(matches!(next(&session), Event::Refused { .. }));
}

#[test]
fn a_handle_edits_from_another_thread_and_waits_for_the_answer() {
    let (session, _) = Session::new(Project::new("poignée"), None, Options::default());
    let handle = session.handle().unwrap();
    let worker = std::thread::spawn(move || {
        let wait = Duration::from_secs(10);
        let created = handle.call(Call::Apply { commands: vec![add_track()], author: "agent".into() }, wait).unwrap();
        // La réponse arrive après l'instantané : il est déjà à jour.
        let after = handle.snapshot();
        let refused = handle.call(Call::Redo, wait).unwrap_err();
        handle.call(Call::Undo, wait).unwrap();
        (created, after, refused, handle)
    });
    let (created, after, refused, handle) = worker.join().unwrap();
    assert_eq!(created.len(), 1);
    assert_eq!(after.project.main().tracks.len(), 1);
    assert_eq!(after.history.done[0].author, "agent");
    assert_eq!(refused, "rien à rétablir");
    assert_eq!(handle.snapshot().project.main().tracks.len(), 0);
    // L'interface a reçu les mêmes instantanés que pour ses propres gestes.
    assert_eq!(changed(&session).project.main().tracks.len(), 1);
    assert_eq!(changed(&session).project.main().tracks.len(), 0);

    // La session fermée, la poignée qui reste ne fait plus rien.
    drop(session);
    let err = handle.call(Call::Undo, Duration::from_secs(10)).unwrap_err();
    assert_eq!(err, "le projet a été fermé");
}
