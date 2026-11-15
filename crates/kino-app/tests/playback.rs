//! La lecture : images rendues d'avance et dans l'ordre, à l'heure de
//! l'horloge, sautées quand le rendu prend du retard ; dans l'application,
//! Espace lance et arrête, la tête de lecture suit.

mod common;

use common::{fixtures, gpu};
use eframe::egui;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::playback::{Clock, ManualClock, ManualTransport, Playback, Preroll, AHEAD};
use kino_app::viewer::{Job, Preview, Shown};
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_render::EffectRegistry;
use kino_session::{Options, Session};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FPS: u32 = 25;

fn frame(n: i64) -> Time {
    Fps::new(FPS, 1).frames_to_time(n)
}

const COLORS: [[u8; 4]; 4] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]];

/// 64×36 à 25 i/s : quatre couleurs unies d'une seconde (rouge, vert, bleu, blanc).
fn colors() -> Project {
    let mut ed = Editor::new(Project::new("couleurs"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(64),
        height: Some(36),
        fps: Some(Fps::new(FPS, 1)),
    })
    .unwrap();
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    for (i, c) in COLORS.iter().enumerate() {
        let clip = ed
            .apply(Command::AddClip {
                track_id: track,
                media_id: None,
                source_sequence_id: None,
                generator: Some(Generator::Solid),
                start: Time::from_secs(i as f64),
                source_in: None,
                duration: Some(Time::from_secs(1.0)),
                audio_track_id: None,
            })
            .unwrap()[0];
        let [r, g, b, _] = c.map(|v| v as f64 / 255.0);
        let value = Value::Color(Color { r, g, b, a: 1.0 });
        ed.apply(Command::SetClipProp { clip_id: clip, name: "color".into(), value }).unwrap();
    }
    ed.project().clone()
}

fn effects() -> Arc<EffectRegistry> {
    Arc::new(EffectRegistry::builtin().0)
}

fn start(project: Project, from: Time, clock: Arc<ManualClock>, notified: Arc<AtomicUsize>) -> Playback {
    let project = Arc::new(project);
    let job =
        Job { sequence_id: project.main().id, project, revision: 1, at: from, preview: Preview::Full, proxies: None };
    let notify = Box::new(move || {
        notified.fetch_add(1, Ordering::SeqCst);
    });
    Playback::start(gpu(), effects(), job, clock, false, true, notify)
}

/// Attend une image de `playback` (au plus 20 s).
fn next(playback: &mut Playback) -> Shown {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(shown) = playback.take() {
            return shown;
        }
        assert!(Instant::now() < deadline, "pas d'image");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn center(shown: &Shown) -> [u8; 4] {
    let p = shown.pixels.as_ref().expect("pixels demandés");
    let (w, h) = (shown.image.width, shown.image.height);
    let i = (((h / 2) * w + w / 2) * 4) as usize;
    [p[i], p[i + 1], p[i + 2], p[i + 3]]
}

#[test]
fn every_frame_comes_in_order_at_its_time() {
    let clock = Arc::new(ManualClock::new(Time::ZERO));
    let mut playback = start(colors(), Time::ZERO, Arc::clone(&clock), Arc::default());
    for n in 0..100 {
        clock.set(frame(n));
        let shown = next(&mut playback);
        assert_eq!(shown.job.at, frame(n), "image {n}");
        assert_eq!(center(&shown), COLORS[n as usize / FPS as usize], "image {n}");
    }
    let stats = playback.stats();
    assert_eq!((stats.shown, stats.skipped, stats.late), (100, 0, 0));
    assert!(!playback.finished());
    clock.set(Time::from_secs(4.0));
    assert!(playback.finished());
}

#[test]
fn frames_are_rendered_ahead_but_not_too_far() {
    let clock = Arc::new(ManualClock::new(Time::ZERO));
    let notified: Arc<AtomicUsize> = Arc::default();
    let mut playback = start(colors(), Time::ZERO, Arc::clone(&clock), Arc::clone(&notified));
    // Horloge arrêtée : le fil remplit sa réserve puis attend.
    let deadline = Instant::now() + Duration::from_secs(20);
    while notified.load(Ordering::SeqCst) < AHEAD {
        assert!(Instant::now() < deadline, "réserve jamais remplie");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(notified.load(Ordering::SeqCst), AHEAD, "pas plus de {AHEAD} images d'avance");
    // L'image de l'instant est déjà prête : aucune attente.
    assert_eq!(playback.take().map(|s| s.job.at), Some(Time::ZERO));
    assert!(playback.take().is_none(), "l'image suivante attend son heure");
}

#[test]
fn a_late_playback_jumps_to_the_clock() {
    let clock = Arc::new(ManualClock::new(Time::ZERO));
    let mut playback = start(colors(), Time::ZERO, Arc::clone(&clock), Arc::default());
    assert_eq!(next(&mut playback).job.at, Time::ZERO);
    // Comme si le rendu avait pris deux secondes : on doit retomber pile sur 2 s (bleu).
    clock.set(Time::from_secs(2.0));
    let shown = loop {
        let shown = next(&mut playback);
        if shown.job.at == Time::from_secs(2.0) {
            break shown;
        }
        assert!(shown.job.at < Time::from_secs(2.0), "jamais d'image du futur");
    };
    assert_eq!(center(&shown), COLORS[2]);
    let stats = playback.stats();
    // Les 49 images entre 0 et 2 s : jamais rendues, jetées en retard, ou montrées en chemin.
    assert_eq!(stats.skipped + stats.late + stats.shown - 2, 49, "{stats:?}");
    assert!(stats.skipped > 0, "le fil doit sauter, pas tout rendre : {stats:?}");
}

#[test]
fn a_real_video_plays_through_open_decoders() {
    // La prise : 6 s à 25 i/s, sur une séquence à la même cadence.
    let path = fixtures().rush.to_string_lossy().into_owned();
    let info = kino_media::probe(&fixtures().rush).unwrap();
    let mut ed = Editor::new(Project::new("prise"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(160),
        height: Some(90),
        fps: Some(Fps::new(FPS, 1)),
    })
    .unwrap();
    let media = ed
        .apply(Command::ImportMedia {
            path,
            kind: MediaKind::Video,
            duration: info.duration,
            width: info.width,
            height: info.height,
            fps: info.fps,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    ed.apply(Command::AddClip {
        track_id: track,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: Some(Time::from_secs(1.0)),
        duration: Some(Time::from_secs(3.0)),
        audio_track_id: None,
    })
    .unwrap();
    let clock = Arc::new(ManualClock::new(Time::ZERO));
    let mut playback = start(ed.project().clone(), Time::ZERO, Arc::clone(&clock), Arc::default());
    let started = Instant::now();
    let mut previous: Option<Vec<u8>> = None;
    for n in 0..75 {
        clock.set(frame(n));
        let shown = next(&mut playback);
        assert_eq!(shown.job.at, frame(n));
        assert!(shown.warnings.is_empty(), "{:?}", shown.warnings);
        // La mire bouge : deux images de suite ne sont jamais identiques.
        let pixels = shown.pixels.clone().unwrap();
        assert!(previous.as_ref() != Some(&pixels), "image {n} identique à la précédente");
        previous = Some(pixels);
    }
    // Avec un ffmpeg lancé par image, 75 images prendraient plusieurs secondes.
    let per_frame = started.elapsed().as_secs_f64() * 1000.0 / 75.0;
    eprintln!("lecture de la prise : {per_frame:.1} ms par image");
}

// ---- Dans l'application ----

fn harness(project: Project) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    for _ in 0..4 {
        harness.step();
    }
    harness
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
}

#[test]
fn space_plays_and_the_playhead_follows_the_clock() {
    let mut harness = harness(colors());
    let transport = Arc::new(ManualTransport::default());
    let clock = Arc::clone(&transport.clock);
    harness.state_mut().viewer_mut().set_transport(transport.clone());
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().viewer().is_playing());
    // Le son et l'horloge partent quand la première image est prête (pré-roulage).
    wait_plays(&mut harness, &transport, 1);
    // 1,6 s : la tête de lecture y est, et l'image montrée est la verte.
    clock.set(Time::from_secs(1.6));
    until(&mut harness, "image à 1,6 s", |app| app.viewer().shown().is_some_and(|s| s.job.at == Time::from_secs(1.6)));
    assert_eq!(harness.state().viewer().playhead, Time::from_secs(1.6));
    // Espace encore : arrêt sur place.
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(!harness.state().viewer().is_playing());
    assert_eq!(harness.state().viewer().playhead, Time::from_secs(1.6));

    // Relancée, puis la tête déplacée ailleurs (image suivante) : la lecture repart de là.
    harness.key_press(egui::Key::Space);
    harness.step();
    wait_plays(&mut harness, &transport, 2);
    harness.state_mut().viewer_mut().playhead = Time::from_secs(3.0);
    harness.step();
    assert!(harness.state().viewer().is_playing());
    wait_plays(&mut harness, &transport, 3);
    assert_eq!(clock.now(), Time::from_secs(3.0));
    until(&mut harness, "image à 3 s", |app| app.viewer().shown().is_some_and(|s| s.job.at == Time::from_secs(3.0)));

    // Au bout : arrêt sur la dernière image ; Espace repart du début.
    clock.set(Time::from_secs(5.0));
    until(&mut harness, "fin de la lecture", |app| !app.viewer().is_playing());
    assert_eq!(harness.state().viewer().playhead, frame(99));
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(harness.state().viewer().is_playing());
    wait_plays(&mut harness, &transport, 4);
    assert_eq!(clock.now(), Time::ZERO);
}

/// Attend que la fausse sortie son ait été lancée `n` fois en tout.
fn wait_plays(harness: &mut Harness<'_, KinoApp>, transport: &ManualTransport, n: u64) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while transport.plays.load(Ordering::Relaxed) < n {
        assert!(Instant::now() < deadline, "le son n'est pas lancé ({n})");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
    assert_eq!(transport.plays.load(Ordering::Relaxed), n);
}

#[test]
fn the_preroll_holds_the_time_until_it_goes() {
    let preroll = Preroll::new(Time::from_secs(2.0));
    assert!(!preroll.started());
    assert_eq!(preroll.now(), Time::from_secs(2.0));
    let clock = Arc::new(ManualClock::new(Time::from_secs(2.0)));
    preroll.go(clock.clone());
    clock.set(Time::from_secs(2.5));
    assert!(preroll.started());
    assert_eq!(preroll.now(), Time::from_secs(2.5));
    // Une seule fois.
    preroll.go(Arc::new(ManualClock::new(Time::ZERO)));
    assert_eq!(preroll.now(), Time::from_secs(2.5));
}

#[test]
fn the_sound_starts_with_the_first_picture() {
    let mut harness = harness(colors());
    let transport = Arc::new(ManualTransport::default());
    harness.state_mut().viewer_mut().set_transport(transport.clone());
    harness.state_mut().viewer_mut().playhead = Time::from_secs(2.0);
    harness.step();
    harness.key_press(egui::Key::Space);
    harness.step();
    wait_plays(&mut harness, &transport, 1);
    // Quand le son part, l'image de départ de la lecture est déjà là.
    let shown = harness.state().viewer().shown().map(|s| s.job.at);
    assert_eq!(shown, Some(Time::from_secs(2.0)));
    assert_eq!(transport.clock.now(), Time::from_secs(2.0));
}

#[test]
fn j_k_l_shuttle_in_both_directions_and_speed_up() {
    let mut harness = harness(colors());
    let transport = Arc::new(ManualTransport::default());
    let clock = Arc::clone(&transport.clock);
    harness.state_mut().viewer_mut().set_transport(transport.clone());
    let speed = |h: &Harness<'_, KinoApp>| h.state().viewer().speed();
    harness.state_mut().viewer_mut().playhead = Time::from_secs(2.0);
    harness.step();

    // L : en avant à vitesse 1 ; encore L : 2, puis 4, 8, et pas plus.
    harness.key_press(egui::Key::L);
    harness.step();
    assert_eq!(speed(&harness), Some(1));
    wait_plays(&mut harness, &transport, 1);
    assert_eq!(transport.speed.load(Ordering::Relaxed), 1);
    for expected in [2, 4, 8, 8] {
        harness.key_press(egui::Key::L);
        harness.step();
        assert_eq!(speed(&harness), Some(expected));
    }
    // K : arrêt, le son aussi.
    let stops = transport.stops.load(Ordering::Relaxed);
    harness.key_press(egui::Key::K);
    harness.step();
    assert_eq!(speed(&harness), None);
    assert!(transport.stops.load(Ordering::Relaxed) > stops);

    // J : à l'envers ; les images arrivent en reculant, et la tête de lecture suit.
    let before = transport.plays.load(Ordering::Relaxed);
    harness.key_press(egui::Key::J);
    harness.step();
    assert_eq!(speed(&harness), Some(-1));
    wait_plays(&mut harness, &transport, before + 1);
    assert_eq!(transport.speed.load(Ordering::Relaxed), -1);
    let from = clock.now();
    clock.set(from - Time::from_secs(1.2));
    let target = Fps::new(FPS, 1).snap_down(clock.now());
    until(&mut harness, "image en reculant", |app| app.viewer().shown().is_some_and(|s| s.job.at == target));
    assert_eq!(harness.state().viewer().playhead, target);
    // L pendant la lecture arrière : en avant, vitesse 1, depuis là.
    let before = transport.plays.load(Ordering::Relaxed);
    harness.key_press(egui::Key::L);
    harness.step();
    assert_eq!(speed(&harness), Some(1));
    wait_plays(&mut harness, &transport, before + 1);
    assert_eq!(clock.now(), target);
    // À l'envers jusqu'au début : arrêt sur la première image.
    let before = transport.plays.load(Ordering::Relaxed);
    harness.key_press(egui::Key::J);
    harness.step();
    wait_plays(&mut harness, &transport, before + 1);
    clock.set(Time(-1));
    until(&mut harness, "arrêt au début", |app| !app.viewer().is_playing());
    assert_eq!(harness.state().viewer().playhead, Time::ZERO);
    // J au début ne fait rien.
    harness.key_press(egui::Key::J);
    harness.step();
    assert_eq!(speed(&harness), None);
}
