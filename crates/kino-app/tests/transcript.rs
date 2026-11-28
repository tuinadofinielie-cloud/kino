//! La fenêtre « Transcription » (étape 7.5) : transcrire dans un fil, aller à un mot, choisir des mots et les
//! retirer du montage, poser des sous-titres. Avec un faux transcripteur.

mod common;

use common::gpu;
use eframe::egui;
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

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

fn s(x: f64) -> Time {
    Time::from_secs(x)
}

fn said() -> Transcript {
    let words = [(0.5, 0.9, "Bonjour"), (1.0, 1.1, "à"), (1.2, 1.6, "tous."), (2.5, 2.8, "Euh,"), (3.0, 3.6, "voilà.")];
    let w: Vec<Word> = words.iter().map(|&(a, b, t)| Word { start: s(a), end: s(b), text: t.into() }).collect();
    Transcript {
        language: "fr".into(),
        provider: String::new(),
        segments: vec![
            Segment { start: s(0.5), end: s(1.6), text: "Bonjour à tous.".into(), words: w[..3].to_vec() },
            Segment { start: s(2.5), end: s(3.6), text: "Euh, voilà.".into(), words: w[3..].to_vec() },
        ],
    }
}

#[test]
fn transcrire_aller_a_un_mot_et_le_retirer() {
    let dir = common::scratch("transcription");
    let wav = dir.join("voix.wav");
    let ok = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=f=220:d=5"])
        .arg(&wav)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok);
    let mut ed = Editor::new(Project::new("Transcription"));
    let a = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: wav.display().to_string(),
            kind: MediaKind::Audio,
            duration: Some(s(5.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: a,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(s(5.0)),
            audio_track_id: None,
        })
        .unwrap()[0];

    let ai = Ai::default().with_provider(Arc::new(Fake::transcriber("Faux transcripteur", said())));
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
    harness.state_mut().transcript_window_mut().open = true;
    settle(&mut harness);
    harness.get_by_label("Choisissez un seul clip avec du son dans la timeline.");
    harness.state_mut().timeline_mut().set_selection([clip]);
    settle(&mut harness);

    harness.get_by_label("Transcrire").click();
    until(&mut harness, "transcription", |app| app.snapshot().revision == 1);
    settle(&mut harness);
    assert!(harness.state().snapshot().project.media(media).unwrap().transcript.is_some());

    // Un clic va au mot ; Maj+clic choisit jusqu'à un autre.
    harness.get_by_label("à").click();
    settle(&mut harness);
    assert_eq!(harness.state().viewer().playhead, s(1.0));
    harness.get_by_label("tous.").click_modifiers(egui::Modifiers::SHIFT);
    settle(&mut harness);
    assert_eq!(harness.state().transcript_window().picked(), 2);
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
    harness.snapshot_options("transcription", &common::snapshot_options());

    harness.get_by_label("Supprimer les mots choisis").click();
    until(&mut harness, "mots retirés", |app| app.snapshot().revision == 2);
    let p = harness.state().snapshot().project.clone();
    let clips = &p.main().tracks[0].clips;
    assert_eq!(clips.len(), 2);
    // « à tous. » (1,0–1,6 s) plus 0,05 s de marge, aligné sur les images à 30 i/s.
    assert_eq!(clips[1].start, p.main().settings.fps.snap(s(0.95)));

    harness.get_by_label("Sous-titres automatiques").click();
    until(&mut harness, "sous-titres", |app| app.snapshot().revision == 3);
    let p = harness.state().snapshot().project.clone();
    assert!(p.main().tracks.iter().any(|t| t.name == "Sous-titres"));
}
