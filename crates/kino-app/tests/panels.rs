//! La fenêtre principale, sans fenêtre : panneaux, textes, raccourcis, et une
//! image de référence (`tests/snapshots/`, régénérée par `UPDATE_SNAPSHOTS=1`).

use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use kino_app::i18n::{self, Lang, TEXTS};
use kino_app::library_ui::FileStatus;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn gpu() -> Arc<kino_render::Gpu> {
    static GPU: OnceLock<Arc<kino_render::Gpu>> = OnceLock::new();
    Arc::clone(GPU.get_or_init(|| {
        Arc::new(kino_render::Gpu::new().expect("le rendu a besoin d'une carte graphique ou du rendu logiciel"))
    }))
}

/// Un projet de démonstration : deux médias (absents du disque), trois
/// pistes ; sur V2 une couleur unie de 0 à 4 s, sur V1 un clip vidéo de 4 à 8 s.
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
            start: Time::from_secs(4.0),
            source_in: None,
            duration: Some(Time::from_secs(4.0)),
            audio_track_id: None,
        })
        .unwrap();
    let solid = editor
        .apply(Command::AddClip {
            track_id: created[3],
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let color = Value::Color(Color { r: 0.9, g: 0.35, b: 0.1, a: 1.0 });
    editor.apply(Command::SetClipProp { clip_id: solid, name: "color".into(), value: color }).unwrap();
    editor.project().clone()
}

fn harness(project: Project, lang: Lang) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, lang).with_gpu_label("carte de test");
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
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "pas de réponse du fil de la session ou de la visionneuse");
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
        // Un texte anglais oublié en français se trahit par ses accents ou ses guillemets.
        let english = en.replace("Français", "");
        assert!(
            !english.contains(['é', 'è', 'à', 'ê', 'ç', 'ù', 'ô', '«', '»']),
            "texte anglais en français pour {key} : {en}"
        );
    }
}

#[test]
fn every_key_used_in_the_code_exists() {
    // Tous les fichiers de `src/`, sous-dossiers compris.
    let mut files = Vec::new();
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                files.push(path);
            }
        }
    }
    assert!(files.iter().any(|f| f.ends_with("app/files.rs")), "sous-dossier non lu");
    let mut used = 0;
    for file in files {
        let code = std::fs::read_to_string(file).unwrap();
        // `self.t("clé")` ou `t("clé")`, pas `fmt("…")` ni `set("…")`.
        for (at, _) in code.match_indices("t(\"") {
            let before = code[..at].chars().next_back().unwrap_or(' ');
            if before.is_alphanumeric() || before == '_' {
                continue;
            }
            let rest = &code[at + 3..];
            let key = &rest[..rest.find('"').unwrap()];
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
    // L'image de la visionneuse arrive de son fil.
    until(&mut harness, |app| app.viewer().shown().is_some());
    // Et l'état des fichiers (tous deux absents), du fil de la bibliothèque.
    let missing = |app: &KinoApp, path| app.library().status(path) == Some(FileStatus::Missing);
    until(&mut harness, |app| missing(app, "rushes/plage.mp4") && missing(app, "rushes/foret.mp4"));
    harness.run();
    assert_eq!(harness.get_all_by_label("Fichier manquant").count(), 2);
    // Les pistes et les clips sont dessinés : ils sont vérifiés par l'image.
    for label in ["Bibliothèque", "Inspecteur", "Timeline", "plage.mp4", "foret.mp4"] {
        harness.get_by_label(label);
    }
    harness.get_by_label("00:00:00:00");
    harness.get_by_label("/ 00:00:08:00");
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
    assert_eq!(harness.state().snapshot().project.main().tracks[0].name, "V9");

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
