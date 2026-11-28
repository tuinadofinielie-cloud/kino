//! La fenêtre « Supprimer l'arrière-plan » (étape 7.7), avec un faux détoureur.

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_ai::fake::Fake;
use kino_ai::Ai;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn ffmpeg(args: &[&str], out: &std::path::Path) {
    let ok = Process::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().expect("ffmpeg").success();
    assert!(ok);
}

#[test]
fn le_clip_choisi_est_detoure_en_un_seul_lot() {
    let dir = common::scratch("detourage");
    let video = dir.join("mire.mkv");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=0.2", "-c:v", "ffv1"], &video);
    let mask = dir.join("masque.png");
    ffmpeg(&["-f", "lavfi", "-i", "color=white:s=160x90", "-frames:v", "1"], &mask);

    let mut ed = Editor::new(Project::new("Détourage"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(160),
        height: Some(90),
        fps: Some(Fps::new(25, 1)),
    })
    .unwrap();
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: video.display().to_string(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(0.2)),
            width: Some(160),
            height: Some(90),
            fps: Some(Fps::new(25, 1)),
            has_audio: Some(false),
        })
        .unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: v,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(0.2)),
            audio_track_id: None,
        })
        .unwrap()[0];

    let ai = Ai::default().with_provider(Arc::new(Fake::segmenter("faux", mask)));
    let (session, snapshot) = Session::new(ed.project().clone(), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test").with_ai(
        ai,
        None,
        Vec::new(),
    );
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().background_window_mut().open = true;
    settle(&mut harness);
    harness.get_by_label("Choisissez un seul clip vidéo dans la timeline.");
    harness.state_mut().timeline_mut().set_selection([clip]);
    settle(&mut harness);
    harness.get_by_label("Détourer").click();
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.state().snapshot().revision == 0 {
        assert!(Instant::now() < deadline, "{:?}", harness.state().background_window().message());
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    let p = harness.state().snapshot().project.clone();
    assert_eq!(p.main().tracks.len(), 2);
    assert_eq!(p.main().tracks[1].name, "Détourage");
    assert_eq!(p.clip(clip).unwrap().prop("matte", Time::ZERO), Some(Value::Text("luma".into())));
    assert_eq!(harness.state().snapshot().history.done.len(), 1, "un seul Ctrl+Z");
}
