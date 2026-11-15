//! Vérifie la vraie sortie son sans faire de bruit : ouvre la carte par
//! défaut, joue une demi-seconde de silence et regarde l'horloge avancer.
//!
//! `cargo run -p kino-app --example sortie_son`

use kino_app::audio::AudioEngine;
use kino_app::playback::Transport;
use kino_app::viewer::{Job, Preview};
use kino_core::{Project, Time};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let engine = match AudioEngine::open() {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("sortie son impossible : {e}");
            std::process::exit(1);
        }
    };
    let rate = engine.shared().rate();
    println!("sortie : {} à {rate} Hz", engine.device());
    let project = Arc::new(Project::new("silence"));
    let job = Job {
        sequence_id: project.main().id,
        project,
        revision: 0,
        at: Time::ZERO,
        preview: Preview::Full,
        proxies: None,
    };
    let clock = engine.play(&job, 1);
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(500));
    let (wall, heard) = (started.elapsed().as_secs_f64(), clock.now().as_secs());
    println!("montre : {wall:.3} s, horloge du son : {heard:.3} s, silences : {}", engine.underruns());
    engine.stop();
    if (wall - heard).abs() > 0.1 || engine.underruns() > 2 {
        eprintln!("l'horloge du son ne suit pas la montre");
        std::process::exit(1);
    }
}
