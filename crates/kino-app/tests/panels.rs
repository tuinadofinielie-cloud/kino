//! La fenêtre principale, sans fenêtre : panneaux, textes, raccourcis, et une
//! image de référence (`tests/snapshots/`, régénérée par `UPDATE_SNAPSHOTS=1`).

use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use kino_app::i18n::{self, Lang, TEXTS};
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn gpu() -> &'static kino_render::Gpu {
    static GPU: OnceLock<kino_render::Gpu> = OnceLock::new();
    GPU.get_or_init(|| kino_render::Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel"))
}

/// Un projet de démonstration : deux médias, trois pistes, un clip.
fn project() -> Project {
    let mut editor = Editor::new(Project::new("Démo"));
    let video = |path: &str| Command::ImportMedia {
        path: path.into(),
        kind: MediaKind::Video,
        duration: Some(Time::from_secs(10.0)),
        width: Some(1920),
        height: Some(1080),
        fps: Some(Fps::new(25, 1)),
        has_audio: Some(true),
    };
    let created = editor
        .apply_batch(&[
            video("rushes/plage.mp4"),
            video("rushes/foret.mp4"),
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V2".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: Some("A1".into()) },
        ])
        .unwrap();
    editor
        .apply(Command::AddClip {
            track_id: created[2],
            media_id: Some(created[0]),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(4.0)),
            audio_track_id: None,
        })
        .unwrap();
    editor.project().clone()
}

fn harness(project: Project, lang: Lang) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app = KinoApp::new(session, snapshot, "carte de test".into(), lang);
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

/// Fait tourner l'interface jusqu'à ce que `done` soit vrai (la session répond
/// depuis son propre fil).
fn until(harness: &mut Harness<'_, KinoApp>, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "la session n'a pas répondu");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

#[test]
fn every_text_has_both_languages() {
    let mut keys = BTreeSet::new();
    for (key, fr, en) in TEXTS {
        assert!(keys.insert(*key), "clé en double : {key}");
        assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "texte vide pour {key}");
    }
}

#[test]
fn every_key_used_in_the_code_exists() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut used = 0;
    for entry in std::fs::read_dir(src).unwrap() {
        let code = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        for piece in code.split(".t(\"").skip(1) {
            let key = &piece[..piece.find('"').unwrap()];
            assert!(TEXTS.iter().any(|(k, _, _)| *k == key), "texte manquant dans i18n.rs : {key}");
            used += 1;
        }
    }
    assert!(used > 20, "les appels à t() n'ont pas été trouvés ({used})");
    assert_eq!(i18n::text(Lang::En, "panel.library"), "Library");
    assert_eq!(i18n::text(Lang::Fr, "inconnue"), "inconnue");
}

#[test]
fn the_panels_show_the_project() {
    let mut harness = harness(project(), Lang::Fr);
    harness.run();
    for label in ["Bibliothèque", "Inspecteur", "Timeline", "plage.mp4", "foret.mp4", "V1", "V2", "A1"] {
        harness.get_by_label(label);
    }
    harness.get_by_label("1 clips");
    harness.snapshot_options("fenetre", &SnapshotOptions::new().threshold(1.0).max_failed_pixels(400));
}

#[test]
fn english_texts() {
    let mut harness = harness(project(), Lang::En);
    harness.run();
    for label in ["Library", "Inspector", "File", "Edit", "View"] {
        harness.get_by_label(label);
    }
}

#[test]
fn undo_and_redo_go_through_the_session() {
    let mut harness = harness(Project::new("Démo"), Lang::Fr);
    harness.run();
    // Le projet de départ n'a rien à annuler : le refus s'affiche.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    std::thread::sleep(Duration::from_millis(100));
    harness.run();
    harness.get_by_label("rien à annuler");

    // Une piste ajoutée par un autre client de la session apparaît.
    harness.state_mut().apply(vec![Command::AddTrack {
        sequence_id: None,
        kind: TrackKind::Video,
        name: Some("V9".into()),
    }]);
    until(&mut harness, |app| app.snapshot().revision == 1);
    harness.run();
    harness.get_by_label("V9");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    until(&mut harness, |app| app.snapshot().revision == 2);
    assert!(app_tracks(harness.state()) == 0 && harness.state().snapshot().can_redo);
    harness.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    until(&mut harness, |app| app.snapshot().revision == 3);
    assert_eq!(app_tracks(harness.state()), 1);
}

fn app_tracks(app: &KinoApp) -> usize {
    app.snapshot().project.main().tracks.len()
}
