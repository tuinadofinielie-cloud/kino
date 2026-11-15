//! L'export depuis l'interface : nom proposé, extension qui suit le
//! préréglage, export dans son fil avec sa progression, annulation propre,
//! un seul export à la fois, et la fenêtre elle-même.

mod common;

use common::{gpu, scratch};
use egui_kittest::{Harness, SnapshotOptions};
use kino_app::actions::Action;
use kino_app::export_ui::Finished;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::path::Path;
use std::time::{Duration, Instant};

/// Une couleur unie pendant `seconds`, en 320×180 à 30 i/s (exports rapides).
fn project(seconds: f64) -> Project {
    let mut ed = Editor::new(Project::new("essai export"));
    let seq = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: seq, name: None, width: Some(320), height: Some(180), fps: None })
        .unwrap();
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(seconds)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let color = Value::Color(Color { r: 0.2, g: 0.5, b: 0.9, a: 1.0 });
    ed.apply(Command::SetClipProp { clip_id: clip, name: "color".into(), value: color }).unwrap();
    ed.project().clone()
}

fn app(project: Project, path: Option<&Path>) -> KinoApp {
    let (session, snapshot) = Session::new(project, path.map(Path::to_path_buf), Options::default());
    KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test")
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into())
        .collect();
    names.sort();
    names
}

#[test]
fn the_proposed_file_follows_the_project_and_the_preset() {
    let dir = scratch("export-nom");
    let mut app = app(project(1.0), Some(&dir.join("mon film.kino")));
    app.run(Action::Export, &eframe::egui::Context::default());
    let window = app.export_window_mut();
    assert!(window.open);
    assert_eq!(Path::new(window.path()), dir.join("mon film.mp4"));
    assert!(window.set_preset("high_quality"));
    assert_eq!(Path::new(window.path()), dir.join("mon film.mov"));
    assert!(window.set_preset("audio_only"));
    assert_eq!(Path::new(window.path()), dir.join("mon film.wav"));
    // Une suite d'images va dans un dossier.
    assert!(window.set_preset("png_sequence"));
    assert_eq!(Path::new(window.path()), dir.join("mon film"));
    assert!(!window.set_preset("inconnu"));
    assert_eq!(window.current().id, "png_sequence");
}

#[test]
fn an_export_runs_in_its_thread_and_reports_its_progress() {
    let dir = scratch("export-fichier");
    let mut app = app(project(2.0), None);
    let out = dir.join("essai.mp4");
    let window = app.export_window_mut();
    window.set_preset("youtube_1080p");
    window.set_path(out.to_string_lossy());
    app.start_export().unwrap();
    // Un seul à la fois.
    assert_eq!(app.start_export().unwrap_err(), "Un export est déjà en cours.");
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(120);
    let message = loop {
        if let Some(f) = app.export_window().fraction() {
            seen.push(f);
        }
        if let Some(message) = app.export_window_mut().poll(Lang::Fr) {
            break message;
        }
        assert!(Instant::now() < deadline, "l'export ne finit pas");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(message.starts_with("Exporté :") && message.contains("essai.mp4"), "{message}");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "progression croissante : {seen:?}");
    assert!(seen.iter().any(|&f| f > 0.0 && f < 1.0), "progression intermédiaire : {seen:?}");
    let Some(Finished::Done(done)) = app.export_window().finished() else { panic!("export pas fini") };
    assert_eq!((done.width, done.height, done.frames), (1920, 1080, 60));
    assert!(!app.export_window().is_running());
    let info = kino_media::probe(&out).unwrap();
    assert_eq!((info.width, info.height), (Some(1920), Some(1080)));
    assert_eq!(files(&dir), vec!["essai.mp4"]);
}

#[test]
fn a_cancelled_export_leaves_nothing() {
    let dir = scratch("export-annule");
    let mut app = app(project(60.0), None);
    let window = app.export_window_mut();
    window.set_preset("high_quality");
    window.set_path(dir.join("long.mov").to_string_lossy());
    app.start_export().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.export_window().fraction().unwrap_or(0.0) <= 0.1 {
        assert!(Instant::now() < deadline, "l'export n'avance pas");
        std::thread::sleep(Duration::from_millis(5));
    }
    app.export_window().cancel();
    let message = app.export_window_mut().wait(Lang::Fr, Duration::from_secs(30)).expect("pas de fin");
    assert_eq!(message, "Export annulé, rien n'a été écrit.");
    assert!(matches!(app.export_window().finished(), Some(Finished::Cancelled)));
    assert!(files(&dir).is_empty(), "{:?}", files(&dir));
}

#[test]
fn the_export_window() {
    let mut app = app(project(4.0), None);
    let ctx = eframe::egui::Context::default();
    app.run(Action::Export, &ctx);
    // Un chemin fixe : l'image ne dépend pas de la machine.
    app.export_window_mut().set_path(r"C:\Exports\essai export.mp4");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    for _ in 0..6 {
        harness.step();
    }
    harness.snapshot_options("export", &SnapshotOptions::new().threshold(1.0).max_failed_pixels(400));
}
