//! Le moteur audio sans carte son : le test joue le rôle de la carte en
//! appelant `render`, et vérifie au sample près ce qui sort et ce que dit
//! l'horloge.

use kino_app::audio::{AudioEngine, Shared};
use kino_app::playback::Transport;
use kino_app::viewer::{Job, Preview};
use kino_core::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;

fn dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-app-son");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
}

/// WAV mono 16 bits 48 kHz de `seconds`, échantillon n = `wave(n)`.
fn wav(name: &str, seconds: usize, wave: impl Fn(usize) -> i16) -> String {
    let path = dir().join(name);
    let frames = seconds * RATE as usize;
    let data: Vec<u8> = (0..frames).flat_map(|n| wave(n).to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(&path, out).unwrap();
    path.to_string_lossy().into_owned()
}

/// Une séquence de 3 s : le son `path` posé de 0 à 3 s.
fn project(path: String) -> Arc<Project> {
    let mut ed = Editor::new(Project::new("son"));
    let media = ed
        .apply(Command::ImportMedia {
            path,
            kind: MediaKind::Audio,
            duration: Some(Time::from_secs(3.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    ed.apply(Command::AddClip {
        track_id: track,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: None,
        duration: Some(Time::from_secs(3.0)),
        audio_track_id: None,
    })
    .unwrap();
    Arc::new(ed.project().clone())
}

/// Un clic d'une seule valeur (0,5) à 1 s pile.
fn click_project() -> Arc<Project> {
    static PATH: OnceLock<String> = OnceLock::new();
    let path = PATH.get_or_init(|| wav("clic.wav", 3, |n| if n == 48_000 { 16_384 } else { 0 }));
    project(path.clone())
}

fn job(project: &Arc<Project>, at: f64) -> Job {
    Job {
        project: Arc::clone(project),
        revision: 1,
        sequence_id: project.main().id,
        at: Time::from_secs(at),
        preview: Preview::Full,
        proxies: None,
    }
}

/// Attente maximale du départ du son : le premier décodage lance ffprobe et ffmpeg, ce qui a pris
/// environ 43 s sur le serveur Windows de l'intégration continue le 2026-11-27 (tous les mixeurs bloqués
/// ensemble dans leur premier décodage, puis 0,3 s pour les tests suivants).
const START: Duration = Duration::from_secs(180);
/// Une fois le son parti, attente maximale entre deux paquets : au-delà, le mixage est bloqué.
const STALL: Duration = Duration::from_secs(20);

/// Fait jouer `frames` instants à la « carte son », par paquets de 480 (10 ms),
/// (la longueur doit en être un multiple), en attendant que le mixage ait rempli le tampon (comme une vraie carte, qui
/// ne demande qu'à son rythme). Renvoie le canal gauche.
fn listen(shared: &Shared, frames: usize) -> Vec<f32> {
    let mut left = Vec::with_capacity(frames);
    let mut buf = vec![0f32; 480 * 2];
    assert_eq!(frames % 480, 0, "des paquets entiers");
    let started = wait_start(shared, || shared.playing());
    while left.len() < frames {
        let wait = Instant::now();
        while !shared.playing() || shared.buffered() < 480 {
            assert!(
                wait.elapsed() < STALL,
                "le mixage ne remplit plus le tampon : {} instants sur {frames} entendus, en lecture : {}, \
                 {} instants prêts, son parti après {started:?}",
                left.len(),
                shared.playing(),
                shared.buffered(),
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        shared.render(&mut buf, 2);
        left.extend(buf.chunks(2).map(|lr| lr[0]));
    }
    left.truncate(frames);
    left
}

/// Attend `ready` (le son parti) au plus [`START`] ; renvoie le temps attendu.
fn wait_start(shared: &Shared, ready: impl Fn() -> bool) -> Duration {
    let begin = Instant::now();
    while !ready() {
        assert!(
            begin.elapsed() < START,
            "le son ne part pas après {:?} (en lecture : {}, {} instants prêts)",
            begin.elapsed(),
            shared.playing(),
            shared.buffered()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    begin.elapsed()
}

fn heard(samples: &[f32]) -> Vec<usize> {
    (0..samples.len()).filter(|&i| samples[i].abs() > 1e-3).collect()
}

#[test]
fn the_click_comes_out_on_its_sample_and_the_clock_counts_what_was_played() {
    let engine = AudioEngine::without_output(RATE);
    let project = click_project();
    let clock = engine.play(&job(&project, 0.0), 1);
    assert_eq!(clock.now(), Time::ZERO);
    let out = listen(engine.shared(), 60_000);
    assert_eq!(heard(&out), vec![48_000]);
    assert!((out[48_000] - 0.5).abs() < 1e-3);
    // 60 000 instants joués : l'horloge dit 1,25 s, pile.
    assert_eq!(clock.now(), Time::from_secs(1.25));
    assert_eq!(engine.underruns(), 0);
}

#[test]
fn playing_again_elsewhere_drops_the_old_sound() {
    let engine = AudioEngine::without_output(RATE);
    let project = click_project();
    engine.play(&job(&project, 0.0), 1);
    listen(engine.shared(), 4_800);
    // Le tampon est plein du son de 0,1 s à 0,3 s : rien ne doit en sortir.
    let clock = engine.play(&job(&project, 0.5), 1);
    assert_eq!(clock.now(), Time::from_secs(0.5));
    let out = listen(engine.shared(), 28_800);
    assert_eq!(heard(&out), vec![24_000]);
    assert_eq!(clock.now(), Time::from_secs(1.1));
}

#[test]
fn speed_and_reverse_move_the_click_and_the_clock() {
    let engine = AudioEngine::without_output(RATE);
    let project = click_project();
    // Deux fois plus vite : le clic de 1 s sort après 0,5 s.
    let clock = engine.play(&job(&project, 0.0), 2);
    let out = listen(engine.shared(), 28_800);
    assert_eq!(heard(&out), vec![24_000]);
    assert_eq!(clock.now(), Time::from_secs(1.2));
    // À l'envers depuis 2 s : l'échantillon 47 999 + 1 = 48 000 sort au 48 000 − 1 = 47 999e instant.
    let clock = engine.play(&job(&project, 2.0), -1);
    let out = listen(engine.shared(), 60_000);
    assert_eq!(heard(&out), vec![47_999]);
    assert_eq!(clock.now(), Time::from_secs(0.75));
}

#[test]
fn stop_silences_and_freezes_the_clock() {
    let engine = AudioEngine::without_output(RATE);
    let path = wav("constant.wav", 3, |_| 16_384);
    let project = project(path);
    let clock = engine.play(&job(&project, 0.0), 1);
    let out = listen(engine.shared(), 4_800);
    assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-3));
    // Les crêtes : 0,5 des deux côtés, remises à zéro par la lecture.
    let levels = engine.levels().unwrap();
    assert!((levels[0] - 0.5).abs() < 1e-3 && (levels[1] - 0.5).abs() < 1e-3, "{levels:?}");
    assert_eq!(engine.levels(), Some([0.0, 0.0]));
    engine.stop();
    let before = clock.now();
    let mut buf = vec![1f32; 960];
    engine.shared().render(&mut buf, 2);
    assert!(buf.iter().all(|&s| s == 0.0), "silence après l'arrêt");
    assert_eq!(clock.now(), before);
}

#[test]
fn a_hungry_card_gets_silence_and_the_clock_waits_for_the_sound() {
    let engine = AudioEngine::without_output(RATE);
    let project = project(wav("constant-faim.wav", 3, |_| 16_384));
    let clock = engine.play(&job(&project, 0.0), 1);
    wait_start(engine.shared(), || engine.shared().playing());
    // La carte demande d'un coup une seconde, bien plus que les 200 ms du tampon.
    let mut buf = vec![0f32; 48_000 * 2];
    engine.shared().render(&mut buf, 2);
    assert_eq!(engine.underruns(), 1);
    // Chaque instant est le son ou du silence, et l'horloge compte exactement le son, pas le
    // silence (le mixage a pu remettre du son en cours de route : le compte reste exact).
    let sound = buf.chunks(2).filter(|lr| (lr[0] - 0.5).abs() < 1e-3).count();
    let silent = buf.chunks(2).filter(|lr| lr[0] == 0.0 && lr[1] == 0.0).count();
    assert_eq!(sound + silent, 48_000);
    assert!((9_000..48_000).contains(&sound), "{sound} instants de son");
    assert_eq!(clock.now(), Time::from_secs(sound as f64 / 48_000.0));
}

#[test]
fn mono_and_surround_cards_get_the_right_channels() {
    let engine = AudioEngine::without_output(RATE);
    let project = project(wav("constant-6.wav", 3, |_| 16_384));
    engine.play(&job(&project, 0.0), 1);
    let shared = engine.shared();
    wait_start(shared, || shared.buffered() >= 960);
    // 6 canaux : gauche et droite d'abord, le reste en silence.
    let mut six = vec![9i16; 480 * 6];
    shared.render(&mut six, 6);
    assert!(six.chunks(6).all(|f| f[0] == f[1] && f[0] > 16_000 && f[2..].iter().all(|&s| s == 0)));
    // Une seule voie : la moyenne des deux.
    let mut mono = vec![0f32; 480];
    shared.render(&mut mono, 1);
    assert!(mono.iter().all(|s| (s - 0.5).abs() < 1e-3));
}
