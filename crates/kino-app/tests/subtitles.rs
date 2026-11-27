//! Sous-titres dans l'application : un .srt importé devient une piste de
//! textes (un seul Ctrl+Z), lisible dans la visionneuse, puis réexporté.

mod common;

use common::gpu;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::time::{Duration, Instant};

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

#[test]
fn an_srt_file_becomes_a_subtitle_track_and_comes_back_out() {
    let dir = common::scratch("sous-titres");
    let srt = dir.join("film.srt");
    std::fs::write(&srt, "1\r\n00:00:00,000 --> 00:00:02,000\r\nUn sous-titre bien lisible\r\n\r\n2\r\n00:00:02,500 --> 00:00:04,000\r\nLa suite\r\n").unwrap();

    // Une image grise sous les sous-titres.
    let mut ed = Editor::new(Project::new("Film"));
    let v1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let back = ed
        .apply(Command::AddClip {
            track_id: v1,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let gray = Value::Color(Color { r: 0.35, g: 0.4, b: 0.45, a: 1.0 });
    ed.apply(Command::SetClipProp { clip_id: back, name: "color".into(), value: gray }).unwrap();

    let (session, snapshot) = Session::new(ed.project().clone(), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.step();
    harness.state_mut().import_subtitles(&srt);
    assert_eq!(harness.state().status_message(), Some("2 sous-titres importés"));
    until(&mut harness, "sous-titres posés", |app| app.snapshot().revision == 1);
    let project = harness.state().snapshot().project.clone();
    let track = project.main().tracks.iter().find(|t| t.name == "Sous-titres").expect("piste des sous-titres");
    assert_eq!(track.clips.len(), 2);

    // La capture : la piste et ses clips. Prise entre deux répliques (2,2 s) : le texte d'un sous-titre est dessiné
    // avec la police du système, qui n'est pas la même sous Windows et sous Linux.
    harness.state_mut().viewer_mut().playhead = Time::from_secs(2.2);
    until(&mut harness, "image entre deux répliques", |app| {
        app.viewer().shown().is_some_and(|s| s.job.revision == 1 && s.job.at == Time::from_secs(2.2))
    });
    harness.run();
    harness.snapshot_options("sous-titres", &common::snapshot_options());

    // Exportés : la piste est trouvée seule (plus haute piste vidéo avec des textes).
    let out = dir.join("sortie.srt");
    let found = harness.state().subtitle_track();
    assert_eq!(found, Some(track.id));
    harness.state_mut().export_subtitles(track.id, &out);
    let cues = read_srt_file(&out).unwrap();
    assert_eq!(
        cues[0],
        Cue { start: Time::ZERO, end: Time::from_secs(2.0), text: "Un sous-titre bien lisible".into() }
    );
    assert_eq!(cues.len(), 2);
}
