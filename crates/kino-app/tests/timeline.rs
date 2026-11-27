//! La timeline : géométrie (temps et pixels, zoom, graduations, ordre des
//! pistes), formes d'onde, et le panneau dans la fenêtre.

mod common;

use common::{fixtures, gpu, scratch, shown};
use eframe::egui;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::library::{Found, Library};
use kino_app::timeline::{rows, ruler_steps, ticks, TimeView, AUDIO_HEIGHT, TRACK_GAP, VIDEO_HEIGHT};
use kino_app::waveform::{self, Peaks};
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::time::{Duration, Instant};

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

#[test]
fn time_and_pixels_round_trip() {
    let view = TimeView { left: secs(10.0), px_per_sec: 50.0 };
    assert_eq!(view.x(secs(12.0)), 100.0);
    assert_eq!(view.time(100.0), secs(12.0));
    assert_eq!(view.x(secs(9.0)), -50.0);
    assert_eq!(view.span(25.0), secs(0.5));
}

#[test]
fn zoom_keeps_the_instant_under_the_mouse() {
    let mut view = TimeView { left: secs(10.0), px_per_sec: 50.0 };
    let under = view.time(300.0);
    view.zoom(2.0, 300.0);
    assert_eq!(view.px_per_sec, 100.0);
    assert!((view.time(300.0).as_secs() - under.as_secs()).abs() < 1e-6);
    // On ne recule jamais avant zéro, et le zoom a des bornes.
    view.zoom(1e-6, 0.0);
    assert_eq!(view.px_per_sec, kino_app::timeline::MIN_PX_PER_SEC);
    view.zoom(1e9, 0.0);
    assert_eq!(view.px_per_sec, kino_app::timeline::MAX_PX_PER_SEC);
    view.scroll(-1e6);
    assert_eq!(view.left, Time::ZERO);
}

#[test]
fn fit_and_reveal() {
    let mut view = TimeView { left: secs(5.0), px_per_sec: 3.0 };
    view.fit(secs(20.0), 1000.0);
    assert_eq!(view.left, Time::ZERO);
    assert!((view.x(secs(20.0)) - 950.0).abs() < 0.01);
    // Une séquence vide garde un zoom lisible.
    view.fit(Time::ZERO, 1000.0);
    assert_eq!(view.px_per_sec, kino_app::timeline::DEFAULT_PX_PER_SEC);

    let mut view = TimeView { left: Time::ZERO, px_per_sec: 100.0 };
    assert!(!view.reveal(secs(5.0), 1000.0));
    assert!(view.reveal(secs(30.0), 1000.0));
    assert!((view.x(secs(30.0)) - 250.0).abs() < 0.01);
    assert!(view.reveal(secs(1.0), 1000.0));
    assert_eq!(view.left, Time::ZERO);
}

#[test]
fn ruler_steps_follow_the_zoom() {
    let fps = Fps::new(25, 1);
    // 40 px/s : un timecode toutes les 5 s, une petite graduation par seconde.
    assert_eq!(ruler_steps(fps, 40.0, 100.0), (secs(5.0), Some(secs(1.0))));
    // Très près : toutes les 5 images, une petite par image.
    assert_eq!(ruler_steps(fps, 1000.0, 100.0), (fps.frames_to_time(5), Some(fps.frames_to_time(1))));
    // Très loin : toutes les 30 min.
    assert_eq!(ruler_steps(fps, 0.06, 100.0).0, secs(1800.0));
    // 29,97 : les pas en images tombent sur des images entières.
    let ntsc = Fps::new(30000, 1001);
    let (major, _) = ruler_steps(ntsc, 3000.0, 100.0);
    assert_eq!(ntsc.snap(major), major);

    let marks: Vec<_> = ticks(secs(5.0), secs(3.0), secs(16.0)).collect();
    assert_eq!(marks, [secs(5.0), secs(10.0), secs(15.0)]);
    assert_eq!(ticks(secs(5.0), Time::ZERO, secs(5.0)).count(), 2);
}

#[test]
fn video_tracks_on_top_last_first_then_audio() {
    let mut editor = Editor::new(Project::new("pistes"));
    for (kind, name) in
        [(TrackKind::Video, "V1"), (TrackKind::Audio, "A1"), (TrackKind::Video, "V2"), (TrackKind::Audio, "A2")]
    {
        editor.apply(Command::AddTrack { sequence_id: None, kind, name: Some(name.into()) }).unwrap();
    }
    let sequence = editor.project().main();
    let rows = rows(sequence);
    let names: Vec<_> = rows.iter().map(|r| sequence.tracks[r.track].name.as_str()).collect();
    assert_eq!(names, ["V2", "V1", "A1", "A2"]);
    assert_eq!(rows[2].top, 2.0 * (VIDEO_HEIGHT + TRACK_GAP));
    assert_eq!(rows[3].height, AUDIO_HEIGHT);
}

#[test]
fn waveform_peaks_follow_the_sound() {
    let peaks = waveform::compute(&fixtures().voice).unwrap();
    assert_eq!(peaks.values.len(), 200);
    assert_eq!(peaks.duration(), secs(2.0));
    // Silence d'abord, puis 0,8.
    assert!(peaks.max(Time::ZERO, secs(0.45)) < 0.01, "{}", peaks.max(Time::ZERO, secs(0.45)));
    let loud = peaks.max(secs(0.6), secs(1.9));
    assert!((loud - 0.8).abs() < 0.02, "{loud}");
    // L'ordre des bornes ne compte pas ; au-delà de la fin, silence.
    assert_eq!(peaks.max(secs(1.9), secs(0.6)), loud);
    assert_eq!(peaks.max(secs(5.0), secs(6.0)), 0.0);
    assert_eq!(Peaks::from_bytes(&peaks.to_bytes()), Some(peaks.clone()));
    assert_eq!(Peaks::from_bytes(b"KWF1\x05\0\0\0ab"), None);

    // Par le fil de la bibliothèque, avec le cache.
    let cache = scratch("ondes");
    let library = Library::start(Some(cache.clone()), Box::new(|| {}));
    library.waveform(shown(&fixtures().voice));
    let Some(Found::Waveform { peaks: Some(found), .. }) = library.wait(Duration::from_secs(30)) else {
        panic!("pas de forme d'onde")
    };
    assert_eq!(*found, peaks);
    let files: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.path()).collect();
    assert!(files.len() == 1 && files[0].extension().unwrap() == "onde", "{files:?}");
    // Un fichier sans son n'en a pas.
    library.waveform(shown(&fixtures().video));
    assert!(matches!(library.wait(Duration::from_secs(30)), Some(Found::Waveform { peaks: None, .. })));
}

/// Deux plans de la prise bord à bord avec un fondu enchaîné, leur son lié
/// sur A1, une couleur unie sur V2, une voix sur A2, une piste A3 muette et
/// verrouillée, des repères sur la séquence et sur un clip.
fn project() -> Project {
    let f = fixtures();
    let mut ed = Editor::new(Project::new("Timeline"));
    let probe = |path: &std::path::Path, kind| {
        let info = kino_media::probe(path).unwrap();
        Command::ImportMedia {
            path: shown(path),
            kind,
            duration: info.duration,
            width: info.width,
            height: info.height,
            fps: info.fps,
            has_audio: Some(info.has_audio()),
        }
    };
    let ids = ed
        .apply_batch(&[
            probe(&f.rush, MediaKind::Video),
            probe(&f.voice, MediaKind::Audio),
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V2".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: Some("A1".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: Some("A2".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: Some("A3".into()) },
        ])
        .unwrap();
    let (rush, voice, v1, v2, a1, a2, a3) = (ids[0], ids[1], ids[2], ids[3], ids[4], ids[5], ids[6]);
    let clip = |track_id, media_id, generator, start: f64, source_in: f64, duration: f64, audio| Command::AddClip {
        track_id,
        media_id,
        source_sequence_id: None,
        generator,
        start: secs(start),
        source_in: Some(secs(source_in)),
        duration: Some(secs(duration)),
        audio_track_id: audio,
    };
    let first = ed.apply(clip(v1, Some(rush), None, 0.0, 0.0, 3.0, Some(a1))).unwrap()[0];
    ed.apply(clip(v1, Some(rush), None, 3.0, 3.0, 3.0, Some(a1))).unwrap();
    let solid = ed.apply(clip(v2, None, Some(Generator::Solid), 1.0, 0.0, 1.5, None)).unwrap()[0];
    ed.apply(clip(a2, Some(voice), None, 2.0, 0.0, 2.0, None)).unwrap();
    let orange = Value::Color(Color { r: 0.95, g: 0.55, b: 0.15, a: 1.0 });
    ed.apply_batch(&[
        Command::SetClipProp { clip_id: solid, name: "color".into(), value: orange },
        Command::AddTransition {
            clip_id: first,
            kind: "cross_dissolve".into(),
            duration: secs(1.0),
            align: CutAlign::Center,
            params: Default::default(),
        },
        Command::SetTrackFlags { track_id: a3, muted: Some(true), locked: Some(true) },
        marker(None, 2.0, 0.0, "Dialogue", MarkerColor::Red),
        marker(None, 4.0, 1.0, "Plan large", MarkerColor::Green),
        marker(Some(first), 1.0, 0.0, "Regard", MarkerColor::Yellow),
    ])
    .unwrap();
    ed.project().clone()
}

fn marker(clip_id: Option<Id>, time: f64, duration: f64, name: &str, color: MarkerColor) -> Command {
    Command::AddMarker {
        sequence_id: None,
        clip_id,
        time: secs(time),
        duration: secs(duration),
        name: name.into(),
        note: String::new(),
        color,
    }
}

fn harness(project: Project, cache: std::path::PathBuf) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app =
        KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test").with_thumb_cache(cache);
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

#[test]
fn the_timeline_shows_clips_transitions_markers_and_waveforms() {
    let f = fixtures();
    let mut harness = harness(project(), scratch("timeline-cache"));
    let (rush, voice) = (shown(&f.rush), shown(&f.voice));
    until(&mut harness, "vignettes et formes d'onde", |app| {
        let lib = app.library();
        lib.thumbnail(&rush).is_some() && lib.waveform(&rush).is_some() && lib.waveform(&voice).is_some()
    });
    until(&mut harness, "image de la visionneuse", |app| app.viewer().shown().is_some());
    harness.run();

    // La séquence (6 s) tient dans la largeur au premier affichage.
    let timeline = harness.state().timeline();
    assert_eq!(timeline.view.left, Time::ZERO);
    let end = timeline.view.x(secs(6.0));
    assert!((end - timeline.width() * 0.95).abs() < 1.0, "{end} / {}", timeline.width());
    harness.snapshot_options(
        "timeline",
        // Vignettes vidéo : jusqu'à 4 000 pixels varient d'une machine à l'autre (voir `snapshot_options`).
        &common::snapshot_options().max_failed_pixels(5000),
    );
}

#[test]
fn ruler_clicks_move_the_playhead_and_the_view_follows_it() {
    let mut harness = harness(project(), scratch("timeline-tete"));
    settle(&mut harness);
    let (ruler, view) = {
        let t = harness.state().timeline();
        (t.ruler, t.view)
    };
    // Un clic sur la règle, à 2,5 s : la tête y va (calée sur une image).
    let at = egui::pos2(ruler.left() + view.x(secs(2.5)), ruler.center().y);
    harness.hover_at(at);
    harness.drag_at(at);
    settle(&mut harness);
    harness.drop_at(at);
    settle(&mut harness);
    let playhead = harness.state().viewer().playhead;
    assert!((playhead.as_secs() - 2.5).abs() <= 0.04 + 1e-9, "{playhead:?}");
    let fps = harness.state().snapshot().project.main().settings.fps;
    assert_eq!(fps.snap(playhead), playhead);

    // Ctrl+molette au-dessus des pistes : zoom autour de la souris.
    let lanes = harness.state().timeline().lanes;
    let over = lanes.center();
    let before = harness.state().timeline().view;
    let under = before.time(over.x - lanes.left());
    harness.hover_at(over);
    settle(&mut harness);
    harness.event_modifiers(
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 3.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Modifiers::COMMAND,
    );
    settle(&mut harness);
    let after = harness.state().timeline().view;
    assert!(after.px_per_sec > before.px_per_sec * 1.2, "{before:?} → {after:?}");
    assert!((after.time(over.x - lanes.left()).as_secs() - under.as_secs()).abs() < 0.05);

    // Fin (touche) : la tête sort de la vue zoomée, la vue la suit.
    harness.state_mut().timeline_mut().view = TimeView { left: Time::ZERO, px_per_sec: 400.0 };
    harness.remove_cursor();
    harness.key_press(egui::Key::End);
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(state.viewer().playhead, secs(6.0));
    let x = state.timeline().view.x(secs(6.0));
    assert!(state.timeline().view.left > Time::ZERO && (0.0..=state.timeline().width()).contains(&x), "{x}");
}

/// Quelques images de l'interface (la visionneuse peut encore demander un
/// rafraîchissement : `run` exigerait le repos).
fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..6 {
        harness.step();
    }
}
