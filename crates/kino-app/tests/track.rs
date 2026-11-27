//! La fenêtre « Suivre un point » : le suivi tourne dans son fil, puis devient
//! un seul lot de commandes (un titre suit l'objet ; Ctrl+Z l'annule).

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::track_ui::Apply;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::time::{Duration, Instant};

const W: usize = 160;
const H: usize = 120;

fn center(i: usize) -> (f64, f64) {
    (40.0 + 2.0 * i as f64, 60.0)
}

/// Une seconde à 30 i/s (FFV1, sans perte) : un objet texturé va de gauche à droite.
fn video() -> PathBuf {
    let dir = common::scratch("suivi");
    let out = dir.join("objet.mkv");
    let mut child = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}"), "-r", "30"])
        .args(["-i", "-", "-c:v", "ffv1", "-pix_fmt", "gray"])
        .arg(&out)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    let mut stdin = child.stdin.take().unwrap();
    for i in 0..30 {
        let (cx, cy) = center(i);
        let frame: Vec<u8> = (0..H)
            .flat_map(|y| {
                (0..W).map(move |x| {
                    let (dx, dy) = (x as f64 - cx, y as f64 - cy);
                    let inside = (1.0 - (dx * dx + dy * dy) / 300.0).max(0.0);
                    ((0.3 + inside * 0.3 * (0.5 * dx).sin() * (0.4 * dy + 1.0).cos()) * 255.0) as u8
                })
            })
            .collect();
        stdin.write_all(&frame).unwrap();
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    out
}

#[test]
fn a_title_follows_the_object_after_one_click() {
    let mut ed = Editor::new(Project::new("Suivi"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(160),
        height: Some(120),
        fps: Some(Fps::new(30, 1)),
    })
    .unwrap();
    let media = ed
        .apply(Command::ImportMedia {
            path: video().to_string_lossy().into_owned(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(1.0)),
            width: Some(W as u32),
            height: Some(H as u32),
            fps: Some(Fps::new(30, 1)),
            has_audio: Some(false),
        })
        .unwrap()[0];
    let v1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let v2 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let add = |ed: &mut Editor, track_id, media_id, generator| {
        ed.apply(Command::AddClip {
            track_id,
            media_id,
            source_sequence_id: None,
            generator,
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0]
    };
    let clip = add(&mut ed, v1, Some(media), None);
    let title = add(&mut ed, v2, None, Some(Generator::Text));

    let (session, snapshot) = Session::new(ed.project().clone(), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 900.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.step();
    harness.state_mut().track_window_mut().open = true;
    for _ in 0..3 {
        harness.step();
    }
    harness.get_by_label("Choisissez un seul clip vidéo dans la timeline.");
    harness.state_mut().timeline_mut().set_selection([clip]);
    for _ in 0..3 {
        harness.step();
    }
    let (x, y) = center(0);
    harness.state_mut().track_window_mut().set(Point { x, y }, Apply::Clip(title));
    harness.step();
    harness.step();
    harness.get_by_label("Suivre").click();
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.state().snapshot().revision == 0 {
        assert!(Instant::now() < deadline, "en attente du suivi : {:?}", harness.state().track_window_message());
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    harness.step();
    assert_eq!(harness.state().track_window_message().as_deref(), Some("30 images suivies"));
    let project = harness.state().snapshot().project.clone();
    let Some(Param::Animated(keys)) = project.clip(title).unwrap().props.get("position") else {
        panic!("position du titre non animée");
    };
    assert_eq!(keys.len(), 30);
    let Value::Point(p) = keys[29].value else { panic!() };
    assert!((p.x - (center(29).0 - x)).abs() < 0.3 && p.y.abs() < 0.3, "{p:?}");
    // L'image de la visionneuse à jour (lente en rendu logiciel), puis la capture.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !harness.state().viewer().shown().is_some_and(|s| s.job.revision == 1) {
        assert!(Instant::now() < deadline, "en attente de la visionneuse");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    harness.run();
    harness.snapshot_options("suivi", &common::snapshot_options());
}
