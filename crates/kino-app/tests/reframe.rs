//! La fenêtre « Recadrer » (étape 7.6) : la séquence recadrée est créée dans un fil, en un seul lot.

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

#[test]
fn une_sequence_carree_est_creee() {
    let dir = common::scratch("recadrage");
    let video = dir.join("mire.mkv");
    let ok = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=1", "-c:v", "ffv1"])
        .arg(&video)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok);
    let mut ed = Editor::new(Project::new("Recadrage"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(320),
        height: Some(180),
        fps: Some(Fps::new(25, 1)),
    })
    .unwrap();
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: video.display().to_string(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(1.0)),
            width: Some(320),
            height: Some(180),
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
        duration: Some(Time::from_secs(1.0)),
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
    harness.state_mut().reframe_window_mut().open = true;
    settle(&mut harness);
    harness.get_by_label("1:1").click();
    settle(&mut harness);
    harness.get_by_label("Créer la séquence recadrée").click();
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.state().snapshot().revision == 0 {
        assert!(Instant::now() < deadline, "{:?}", harness.state().reframe_window().message());
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    let p = harness.state().snapshot().project.clone();
    assert_eq!(p.sequences.len(), 2);
    let made = &p.sequences[1];
    assert_eq!((made.settings.width, made.settings.height, made.name.as_str()), (180, 180, "Séquence 1 1:1"));
    assert_eq!(harness.state().snapshot().history.done.len(), 1, "un seul Ctrl+Z");
}
