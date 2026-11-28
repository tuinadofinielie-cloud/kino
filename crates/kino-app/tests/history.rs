//! La fenêtre Historique : les étapes avec leur auteur, un clic pour revenir
//! à une étape, et Ctrl+Z qui annule aussi bien un geste d'agent.

mod common;

use common::gpu;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::actions::Action;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::time::{Duration, Instant};

fn harness() -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(Project::new("historique"), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
}

fn track(kind: TrackKind) -> Command {
    Command::AddTrack { sequence_id: None, kind, name: None }
}

fn tracks(app: &KinoApp) -> usize {
    app.snapshot().project.main().tracks.len()
}

#[test]
fn the_history_shows_who_did_what_and_brings_the_project_back() {
    let mut harness = harness();
    harness.state_mut().apply(vec![track(TrackKind::Video)]);
    until(&mut harness, "geste de l'utilisateur", |app| app.snapshot().revision == 1);
    harness.state_mut().apply_as(vec![track(TrackKind::Video), track(TrackKind::Audio)], "claude-code");
    until(&mut harness, "geste de l'agent", |app| app.snapshot().revision == 2);
    let history = &harness.state().snapshot().history;
    assert_eq!(history.done[1].author, "claude-code");

    harness.state_mut().run(Action::History, &egui::Context::default());
    for _ in 0..4 {
        harness.step();
    }
    harness.snapshot_options("historique", &common::snapshot_options().threshold(1.0).max_failed_pixels(400));

    // Ctrl+Z annule l'étape de l'agent comme une autre.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    until(&mut harness, "annulation", |app| tracks(app) == 1);
    assert_eq!(harness.state().snapshot().history.undone[0].author, "claude-code");

    // Un clic sur le début : tout est défait ; sur l'étape de l'agent : tout revient.
    harness.get_by_label("Début (projet ouvert)").click();
    until(&mut harness, "retour au début", |app| tracks(app) == 0);
    harness.get_by_label_contains("claude-code ·").click();
    until(&mut harness, "retour à l'étape de l'agent", |app| tracks(app) == 3);
    assert_eq!(harness.state().snapshot().history.done.len(), 2);
}

#[test]
fn step_labels_are_translated() {
    use kino_app::history_ui::{author_label, step_label};
    let step = Step { author: "codex".into(), commands: vec!["add_clip", "add_clip", "move_clip", "inconnue"] };
    assert_eq!(step_label(Lang::Fr, &step), "Ajouter un clip ×2, Déplacer un clip, inconnue");
    assert_eq!(step_label(Lang::En, &step), "Add clip ×2, Move clip, inconnue");
    assert_eq!(author_label(Lang::Fr, USER), "Vous");
    assert_eq!(author_label(Lang::En, "codex"), "codex");
}

/// Chaque commande que connaissent les agents a un nom lisible dans l'historique.
#[test]
fn every_command_has_a_readable_name() {
    for tool in kino_agent::tools::list() {
        let name = tool["name"].as_str().unwrap();
        if kino_agent::tools::is_command(name) {
            for lang in [kino_app::i18n::Lang::Fr, kino_app::i18n::Lang::En] {
                let label = kino_app::history_ui::command_label(lang, name);
                assert_ne!(label, name, "pas de nom pour la commande {name}");
            }
        }
    }
}
