//! Le menu Fichier : nouveau, ouvrir, enregistrer sous, projets récents,
//! question avant de fermer un projet modifié, récupération après un
//! plantage. Les dialogues natifs ne se testent pas : on passe par les
//! méthodes qu'ils appellent (`open_path`, `save_as_path`).

mod common;

use common::{gpu, scratch};
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::app::{Answer, Next, Prompt, SessionSetup};
use kino_app::i18n::Lang;
use kino_app::settings::Settings;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{recovery_path, Options, Session};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Un projet de `tracks` pistes vidéo, enregistré dans `path`.
fn write_project(path: &Path, name: &str, tracks: usize) {
    let mut editor = Editor::new(Project::new(name));
    for _ in 0..tracks {
        editor.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap();
    }
    editor.save(path).unwrap();
}

fn tracks_on_disk(path: &Path) -> usize {
    Editor::load(path).unwrap().project().main().tracks.len()
}

fn app(settings: &Path, setup: SessionSetup) -> KinoApp {
    let (session, snapshot) = Session::new(Project::new(""), None, setup.options());
    KinoApp::new(session, snapshot, gpu(), None, Lang::Fr)
        .with_gpu_label("carte de test")
        .with_settings(settings.to_path_buf())
        .with_session_setup(setup)
}

fn window(app: KinoApp) -> Harness<'static, KinoApp> {
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    settle(&mut harness);
    harness
}

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

fn tracks(app: &KinoApp) -> usize {
    app.snapshot().project.main().tracks.len()
}

/// Modifie le projet ouvert (une piste de plus) et attend l'instantané.
fn touch(harness: &mut Harness<'_, KinoApp>) {
    let before = harness.state().snapshot().revision;
    harness.state_mut().apply(vec![Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }]);
    until(harness, "modification", |app| app.snapshot().revision > before && app.snapshot().dirty);
}

fn answer(harness: &mut Harness<'_, KinoApp>, answer: Answer) {
    let ctx = harness.ctx.clone();
    harness.state_mut().answer(answer, &ctx);
    settle(harness);
}

fn request(harness: &mut Harness<'_, KinoApp>, next: Next) {
    let ctx = harness.ctx.clone();
    harness.state_mut().request(next, &ctx);
    settle(harness);
}

#[test]
fn opening_and_new_replace_the_project_and_fill_the_recent_list() {
    let dir = scratch("fichier-ouvrir");
    let (a, b) = (dir.join("a.kino"), dir.join("b.kino"));
    write_project(&a, "A", 1);
    write_project(&b, "B", 2);
    let settings = dir.join("settings.json");
    let mut harness = window(app(&settings, SessionSetup::default()).startup(Some(a.clone())));
    assert_eq!(harness.state().snapshot().path.as_deref(), Some(a.as_path()));
    assert_eq!(tracks(harness.state()), 1);
    assert_eq!(harness.state().recent(), &[a.to_string_lossy().into_owned()]);

    // Projet modifié : on demande avant d'ouvrir b ; « Ne pas enregistrer ».
    touch(&mut harness);
    request(&mut harness, Next::Open(b.clone()));
    assert_eq!(harness.state().prompt(), Some(&Prompt::Unsaved(Next::Open(b.clone()))));
    harness.get_by_label("Modifications non enregistrées");
    harness.get_by_label("Ne pas enregistrer").click();
    settle(&mut harness);
    assert!(harness.state().prompt().is_none());
    assert_eq!(harness.state().snapshot().path.as_deref(), Some(b.as_path()));
    assert_eq!(tracks(harness.state()), 2);
    assert_eq!(tracks_on_disk(&a), 1, "a n'a pas été enregistré");
    assert_eq!(harness.state().recent()[..2], [b.to_string_lossy().into_owned(), a.to_string_lossy().into_owned()]);
    // La visionneuse montre le nouveau projet (les révisions repartent de zéro).
    until(&mut harness, "image du nouveau projet", |app| {
        app.viewer().shown().is_some_and(|s| Arc::ptr_eq(&s.job.project, &app.snapshot().project))
    });

    // Rouvrir a le remet en tête, sans doublon ; la liste est dans les réglages.
    request(&mut harness, Next::Open(a.clone()));
    assert_eq!(harness.state().recent().len(), 2);
    assert_eq!(Settings::load(&settings).0.recent[0], a.to_string_lossy());

    // Nouveau (projet enregistré : pas de question), au clavier.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    settle(&mut harness);
    assert!(harness.state().prompt().is_none());
    assert!(harness.state().snapshot().path.is_none());
    assert_eq!(tracks(harness.state()), 0);
}

#[test]
fn saving_first_then_carrying_on() {
    let dir = scratch("fichier-enregistrer");
    let a = dir.join("a.kino");
    write_project(&a, "A", 1);
    let mut harness = window(app(&dir.join("settings.json"), SessionSetup::default()).startup(Some(a.clone())));
    touch(&mut harness);
    // Ctrl+N sur un projet modifié : « Enregistrer », puis le projet neuf.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    settle(&mut harness);
    assert_eq!(harness.state().prompt(), Some(&Prompt::Unsaved(Next::New)));
    harness.get_by_label("Enregistrer").click();
    until(&mut harness, "projet neuf", |app| app.snapshot().path.is_none());
    assert_eq!(tracks(harness.state()), 0);
    assert_eq!(tracks_on_disk(&a), 2, "a enregistré avant d'être fermé");

    // Annuler : rien ne change.
    touch(&mut harness);
    request(&mut harness, Next::New);
    answer(&mut harness, Answer::Cancel);
    assert!(harness.state().prompt().is_none());
    assert_eq!(tracks(harness.state()), 1);

    // Enregistrer sous un nom sans extension : « .kino » est ajouté, le fichier devient le projet.
    harness.state_mut().save_as_path(dir.join("film"));
    let film = dir.join("film.kino");
    until(&mut harness, "enregistré sous", |app| app.snapshot().path.as_deref() == Some(film.as_path()));
    assert!(!harness.state().snapshot().dirty);
    assert_eq!(tracks_on_disk(&film), 1);
    assert_eq!(harness.state().recent()[0], film.to_string_lossy());
}

#[test]
fn a_newer_recovery_copy_is_offered_when_opening() {
    let dir = scratch("fichier-recuperation");
    let a = dir.join("a.kino");
    write_project(&a, "A", 1);
    // Plantage simulé : une copie plus récente, avec trois pistes.
    write_project(&recovery_path(&a), "A", 3);
    let mut harness = window(app(&dir.join("settings.json"), SessionSetup::default()).startup(Some(a.clone())));
    assert_eq!(harness.state().prompt(), Some(&Prompt::Recover { path: a.clone() }));
    harness.get_by_label("Reprendre la copie");
    until(&mut harness, "image de la visionneuse", |app| {
        app.viewer().shown().is_some_and(|s| Arc::ptr_eq(&s.job.project, &app.snapshot().project))
    });
    harness.run();
    harness
        .snapshot_options("recuperation", &egui_kittest::SnapshotOptions::new().threshold(1.0).max_failed_pixels(600));
    harness.get_by_label("Reprendre la copie").click();
    settle(&mut harness);
    let snap = harness.state().snapshot();
    assert_eq!(tracks(harness.state()), 3);
    assert!(snap.dirty, "la copie reprise est à enregistrer");
    assert_eq!(snap.path.as_deref(), Some(a.as_path()));
    assert_eq!(tracks_on_disk(&a), 1, "le fichier n'est pas touché avant l'enregistrement");

    // Autre plantage ; cette fois on garde le fichier enregistré : la copie disparaît.
    write_project(&recovery_path(&a), "A", 5);
    request(&mut harness, Next::Open(a.clone()));
    answer(&mut harness, Answer::Discard(Next::Open(a.clone())));
    assert_eq!(harness.state().prompt(), Some(&Prompt::Recover { path: a.clone() }));
    answer(&mut harness, Answer::DropCopy);
    assert_eq!(tracks(harness.state()), 1);
    assert!(!harness.state().snapshot().dirty);
    assert!(!recovery_path(&a).exists());
}

#[test]
fn an_untitled_copy_is_offered_at_startup() {
    let dir = scratch("fichier-sans-titre");
    let copy = dir.join("sans-titre.kino.recovery");
    let setup = || SessionSetup { untitled_recovery: Some(copy.clone()), notify: None };
    write_project(&copy, "brouillon", 2);

    // Ouvrir un autre projet au lancement ne l'efface pas.
    let a = dir.join("a.kino");
    write_project(&a, "A", 1);
    drop(window(app(&dir.join("settings.json"), setup()).startup(Some(a))));
    assert!(copy.exists(), "la copie d'un plantage doit survivre");

    // Sans projet au lancement, elle est proposée ; Échap ne suffit pas à répondre.
    let mut harness = window(app(&dir.join("settings.json"), setup()).startup(None));
    assert_eq!(harness.state().prompt(), Some(&Prompt::RecoverUntitled(copy.clone())));
    harness.key_press(Key::Escape);
    settle(&mut harness);
    assert!(harness.state().prompt().is_some());
    answer(&mut harness, Answer::Cancel);
    assert!(harness.state().prompt().is_some(), "il faut reprendre ou supprimer");
    harness.get_by_label("Reprendre ce projet").click();
    settle(&mut harness);
    assert_eq!(harness.state().snapshot().project.name, "brouillon");
    assert_eq!(tracks(harness.state()), 2);
    assert!(harness.state().snapshot().dirty && harness.state().snapshot().path.is_none());
    drop(harness);
    // Fermeture voulue d'un projet repris et non enregistré : la copie part avec.
    assert!(!copy.exists());

    // « Supprimer la copie ».
    write_project(&copy, "brouillon", 2);
    let mut harness = window(app(&dir.join("settings.json"), setup()).startup(None));
    harness.get_by_label("Supprimer la copie").click();
    settle(&mut harness);
    assert!(harness.state().prompt().is_none());
    assert!(!copy.exists());
    assert_eq!(tracks(harness.state()), 0);
}

#[test]
fn a_missing_recent_project_is_reported_and_forgotten() {
    let dir = scratch("fichier-disparu");
    let settings = dir.join("settings.json");
    let gone: PathBuf = dir.join("disparu.kino");
    let start = Settings { recent: vec![gone.to_string_lossy().into_owned()], ..Settings::default() };
    start.save(&settings).unwrap();
    let mut harness = window(app(&settings, SessionSetup::default()));
    assert_eq!(harness.state().recent().len(), 1);
    request(&mut harness, Next::Open(gone.clone()));
    let message = harness.state().message().unwrap_or_default().to_owned();
    assert!(message.contains("Ouverture impossible") && message.contains("disparu.kino"), "{message}");
    assert!(harness.state().recent().is_empty());
    assert!(Settings::load(&settings).0.recent.is_empty());
}

#[test]
fn the_session_options_keep_their_setup() {
    let copy = PathBuf::from("ailleurs.recovery");
    let options: Options = SessionSetup { untitled_recovery: Some(copy.clone()), notify: None }.options();
    assert_eq!(options.untitled_recovery, Some(copy));
}
