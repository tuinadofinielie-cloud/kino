//! La fenêtre « Repérer les plans » (étape 7.3) : repérage dans un fil, puis coupes en un seul lot.

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::process::Command as Process;
use std::time::{Duration, Instant};

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

#[test]
fn les_plans_sont_reperes_puis_coupes() {
    let dir = common::scratch("plans");
    let video = dir.join("plans.mkv");
    let status = Process::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2"])
        .args(["-f", "lavfi", "-i", "smptebars=s=160x90:r=25:d=1"])
        .args(["-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0", "-c:v", "ffv1"])
        .arg(&video)
        .status()
        .expect("ffmpeg");
    assert!(status.success());
    let mut ed = Editor::new(Project::new("Plans"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: None,
        height: None,
        fps: Some(Fps::new(25, 1)),
    })
    .unwrap();
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: video.display().to_string(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(3.0)),
            width: Some(160),
            height: Some(90),
            fps: Some(Fps::new(25, 1)),
            has_audio: Some(false),
        })
        .unwrap()[0];
    ed.apply(Command::AddClip {
        track_id: v,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: None,
        duration: Some(Time::from_secs(3.0)),
        audio_track_id: None,
    })
    .unwrap();

    let (session, snapshot) = Session::new(ed.project().clone(), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().scenes_window_mut().open = true;
    settle(&mut harness);
    harness.get_by_label("Repérer").click();
    until(&mut harness, "repérage", |app| !app.scenes_window().running() && app.scenes_window().message().is_some());
    settle(&mut harness);
    assert_eq!(harness.state().scenes_window().found(), 1, "{:?}", harness.state().scenes_window().message());
    harness.get_by_label("1 changement(s) de plan");

    harness.get_by_label("Couper aux plans").click();
    until(&mut harness, "coupe", |app| app.snapshot().revision == 1);
    let project = harness.state().snapshot().project.clone();
    let starts: Vec<f64> = project.main().tracks[0].clips.iter().map(|c| c.start.as_secs()).collect();
    assert_eq!(starts, [0.0, 2.0]);
}
