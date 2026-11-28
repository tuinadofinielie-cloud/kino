//! La fenêtre « Supprimer les silences » (étape 7.2) : repérage dans un fil, puis retrait en un seul lot.

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::path::Path;
use std::sync::Arc;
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

/// Un WAV mono 16 bits à 48 kHz : des morceaux (secondes, amplitude) d'un la à 440 Hz.
fn write_wav(path: &Path, parts: &[(f64, f64)]) {
    let rate = 48_000u32;
    let mut data = Vec::new();
    let mut n = 0u64;
    for &(secs, amp) in parts {
        for _ in 0..(secs * rate as f64).round() as u64 {
            let x = amp * (2.0 * std::f64::consts::PI * 440.0 * n as f64 / rate as f64).sin();
            data.extend_from_slice(&((x * 32767.0) as i16).to_le_bytes());
            n += 1;
        }
    }
    let mut wav = Vec::new();
    for chunk in [
        &b"RIFF"[..],
        &(36 + data.len() as u32).to_le_bytes(),
        b"WAVEfmt ",
        &16u32.to_le_bytes(),
        &1u16.to_le_bytes(),
        &1u16.to_le_bytes(),
        &rate.to_le_bytes(),
        &(rate * 2).to_le_bytes(),
        &2u16.to_le_bytes(),
        &16u16.to_le_bytes(),
        b"data",
        &(data.len() as u32).to_le_bytes(),
        &data,
    ] {
        wav.extend_from_slice(chunk);
    }
    std::fs::write(path, wav).unwrap();
}

#[test]
fn les_silences_sont_reperes_montres_puis_retires() {
    let dir = common::scratch("silences");
    let wav = dir.join("voix.wav");
    write_wav(&wav, &[(1.0, 0.5), (1.5, 0.0), (1.0, 0.5), (1.0, 0.0), (0.5, 0.5)]);
    let mut ed = Editor::new(Project::new("Silences"));
    let a = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: wav.display().to_string(),
            kind: MediaKind::Audio,
            duration: Some(Time::from_secs(5.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    ed.apply(Command::AddClip {
        track_id: a,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: None,
        duration: Some(Time::from_secs(5.0)),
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
    harness.state_mut().silences_window_mut().open = true;
    settle(&mut harness);
    // Rien à retirer tant qu'on n'a pas repéré.
    harness.get_by_label("Retirer").click();
    settle(&mut harness);
    assert_eq!(harness.state().snapshot().revision, 0);

    harness.get_by_label("Repérer").click();
    until(&mut harness, "repérage", |app| {
        !app.silences_window().running() && app.silences_window().message().is_some()
    });
    settle(&mut harness);
    assert_eq!(harness.state().silences_window().found(), 2, "{:?}", harness.state().silences_window().message());
    harness.get_by_label("1.10 s à 2.40 s");
    harness.get_by_label("3.60 s à 4.40 s");
    {
        let deadline = Instant::now() + Duration::from_secs(60);
        // L'image de la visionneuse arrive d'un fil : la capture attend celle du projet tel qu'il est.
        while !harness
            .state()
            .viewer()
            .shown()
            .is_some_and(|s| Arc::ptr_eq(&s.job.project, &harness.state().snapshot().project))
        {
            assert!(Instant::now() < deadline, "image de la visionneuse à jour");
            std::thread::sleep(Duration::from_millis(10));
            harness.step();
        }
    }
    harness.snapshot_options("silences", &common::snapshot_options());

    harness.get_by_label("Retirer").click();
    until(&mut harness, "retrait", |app| app.snapshot().revision == 1);
    let project = harness.state().snapshot().project.clone();
    let clips = &project.main().tracks[0].clips;
    assert_eq!(clips.len(), 3);
    assert_eq!(project.main().duration(), Time::from_secs(2.9));
    assert_eq!(harness.state().snapshot().history.done.last().unwrap().commands, ["remove_ranges"]);
}
