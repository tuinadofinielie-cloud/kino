//! Les oscilloscopes : Ctrl+Maj+G ouvre la fenêtre, qui montre la forme
//! d'onde et le vecteurscope de l'image de la visionneuse.

mod common;

use common::gpu;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::scopes_ui::vector_position;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::time::{Duration, Instant};

/// Une couleur unie rouge sur toute l'image, et un carré blanc par-dessus.
fn project() -> Project {
    let mut ed = Editor::new(Project::new("Oscilloscopes"));
    let solid = |ed: &mut Editor, track: Id| {
        ed.apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(2.0)),
            audio_track_id: None,
        })
        .unwrap()[0]
    };
    let v1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let v2 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let red = solid(&mut ed, v1);
    let red_color = Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
    ed.apply(Command::SetClipProp { clip_id: red, name: "color".into(), value: red_color }).unwrap();
    let white = solid(&mut ed, v2);
    ed.apply(Command::SetClipProp {
        clip_id: white,
        name: "scale".into(),
        value: Value::Point(Point { x: 0.3, y: 0.3 }),
    })
    .unwrap();
    ed.project().clone()
}

#[test]
fn the_scopes_window_shows_the_viewer_image() {
    let (session, snapshot) = Session::new(project(), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.step();
    assert!(!harness.state().scopes_window().open);
    harness.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::G);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !harness.state().scopes_window().ready() {
        assert!(Instant::now() < deadline, "en attente : oscilloscopes");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    for _ in 0..3 {
        harness.step();
    }
    assert!(harness.state().scopes_window().open);
    harness.get_by_label("Forme d'onde (luma)");
    harness.get_by_label("Vecteurscope");
    harness.snapshot_options("oscilloscopes", &common::snapshot_options());
}

#[test]
fn targets_sit_where_the_shader_puts_colors() {
    // Gris au centre ; rouge à gauche du centre, près du haut ; bleu près du bord droit (échelle 0,9).
    assert_eq!(vector_position([0.5, 0.5, 0.5]), (0.5, 0.5));
    let (u, v) = vector_position([1.0, 0.0, 0.0]);
    assert!((u - 0.3969).abs() < 1e-3 && (v - 0.05).abs() < 1e-3, "{u}, {v}");
    let (u, _) = vector_position([0.0, 0.0, 1.0]);
    assert!((u - 0.95).abs() < 1e-3);
}
