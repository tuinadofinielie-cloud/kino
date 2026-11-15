//! La lecture en temps réel, mesurée (jalon 4, étape 4.8).
//!
//! `cargo run --release -p kino-app --example lecture` : fabrique une vidéo
//! 1080p et une 4K (mire animée, H.264 comme une caméra), puis lit chacune
//! huit secondes à l'heure de la montre, depuis l'original puis depuis son
//! proxy, comme la visionneuse (pré-roulage, image gardée sur la carte, prise
//! toutes les 16 ms). Affiche les images montrées, sautées et en retard. Les résultats de
//! référence sont dans `docs/MESURES.md`.

use kino_app::playback::{Clock, Playback, Preroll, WallClock};
use kino_app::viewer::{Job, Preview};
use kino_core::*;
use kino_render::{EffectRegistry, Gpu, Proxy, ProxyMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SECONDS: f64 = 8.0;

struct Source {
    name: &'static str,
    w: u32,
    h: u32,
    fps: u32,
}

const SOURCES: [Source; 2] = [
    Source { name: "1080p 25 i/s", w: 1920, h: 1080, fps: 25 },
    Source { name: "4K 30 i/s", w: 3840, h: 2160, fps: 30 },
];

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join("kino-mesures-lecture");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// La vidéo de mesure (fabriquée une fois) : image clé toutes les 2 s, comme beaucoup de caméras.
fn video(s: &Source) -> PathBuf {
    let path = dir().join(format!("mire-{}x{}-{}.mp4", s.w, s.h, s.fps));
    if !path.exists() {
        let input = format!("testsrc2=s={}x{}:r={}:d={}", s.w, s.h, s.fps, SECONDS + 2.0);
        let gop = (2 * s.fps).to_string();
        let status = kino_media::ffmpeg_command()
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", &input])
            .args(["-c:v", "libx264", "-preset", "fast", "-crf", "20", "-g", &gop, "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()
            .expect("ffmpeg");
        assert!(status.success(), "vidéo de mesure impossible");
    }
    path
}

fn project(path: &Path, s: &Source) -> Arc<Project> {
    let mut ed = Editor::new(Project::new("mesure"));
    let seq = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: seq, name: None, width: Some(s.w), height: Some(s.h), fps: None })
        .unwrap();
    let fps = Fps::new(s.fps, 1);
    // La cadence ne change que sur une séquence vide : c'est le cas ici.
    ed.apply(Command::SetSequence { sequence_id: seq, name: None, width: None, height: None, fps: Some(fps) }).unwrap();
    let ids = ed
        .apply_batch(&[
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None },
            Command::ImportMedia {
                path: path.to_string_lossy().into_owned(),
                kind: MediaKind::Video,
                duration: Some(Time::from_secs(SECONDS + 2.0)),
                width: Some(s.w),
                height: Some(s.h),
                fps: Some(fps),
                has_audio: Some(false),
            },
        ])
        .unwrap();
    ed.apply(Command::AddClip {
        track_id: ids[0],
        media_id: Some(ids[1]),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: None,
        duration: Some(Time::from_secs(SECONDS + 2.0)),
        audio_track_id: None,
    })
    .unwrap();
    Arc::new(ed.project().clone())
}

struct Measured {
    shown: u64,
    expected: u64,
    skipped: u64,
    late: u64,
    first: Duration,
    /// Sautées pendant l'attente de la première image.
    skipped_at_start: u64,
}

fn play(
    gpu: &Arc<Gpu>,
    effects: &Arc<EffectRegistry>,
    project: &Arc<Project>,
    preview: Preview,
    proxies: Option<Arc<ProxyMap>>,
) -> Measured {
    let job = Job {
        sequence_id: project.main().id,
        project: Arc::clone(project),
        revision: 1,
        at: Time::ZERO,
        preview,
        proxies,
    };
    let started = Instant::now();
    // Comme la visionneuse : le temps part quand la première image est prête.
    let preroll = Arc::new(Preroll::new(Time::ZERO));
    let clock: Arc<dyn Clock> = Arc::clone(&preroll) as Arc<dyn Clock>;
    let mut playback =
        Playback::start(Arc::clone(gpu), Arc::clone(effects), job, Arc::clone(&clock), false, false, Box::new(|| {}));
    let mut first = None;
    let mut skipped_at_start = 0;
    while clock.now() < Time::from_secs(SECONDS) {
        if playback.take().is_some() && first.is_none() {
            first = Some(started.elapsed());
            skipped_at_start = playback.stats().skipped;
            preroll.go(Arc::new(WallClock::new(Time::ZERO, 1)));
        }
        if let Some(e) = playback.failure() {
            panic!("lecture : {e}");
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let stats = playback.stats();
    let fps = project.main().settings.fps;
    Measured {
        shown: stats.shown,
        expected: (SECONDS * fps.num as f64 / fps.den as f64) as u64,
        skipped: stats.skipped,
        late: stats.late,
        first: first.unwrap_or_default(),
        skipped_at_start,
    }
}

fn main() {
    let gpu = Arc::new(Gpu::new().expect("carte graphique"));
    let effects = Arc::new(EffectRegistry::builtin().0);
    println!("Carte : {}", gpu.adapter());
    println!("| Source | Lu depuis | Aperçu | Images montrées | Sautées (au départ) | En retard | Première image |");
    println!("|---|---|---|---|---|---|---|");
    for s in &SOURCES {
        let path = video(s);
        let project = project(&path, s);
        let size = kino_media::proxy_size(s.w, s.h, kino_media::PROXY_SIDE).unwrap();
        let proxy_path = dir().join(format!("proxy-{}x{}.mp4", s.w, s.h));
        let _ = std::fs::remove_file(&proxy_path);
        let info = kino_media::probe(&path).unwrap();
        let t = Instant::now();
        kino_media::make_proxy(&path, &info, &proxy_path, size, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let build = t.elapsed().as_secs_f64();
        let mut map = ProxyMap::new();
        map.insert(project.media[0].path.clone(), Proxy { path: proxy_path, width: size.0, height: size.1 });
        let map = Arc::new(map);
        for (from, preview, proxies) in [
            ("original", Preview::Full, None),
            ("original", Preview::Half, None),
            ("proxy", Preview::Full, Some(Arc::clone(&map))),
            ("proxy", Preview::Half, Some(Arc::clone(&map))),
        ] {
            let m = play(&gpu, &effects, &project, preview, proxies);
            println!(
                "| {} | {from} | {:?} | {} / {} ({:.0} %) | {} ({}) | {} | {:.0} ms |",
                s.name,
                preview,
                m.shown,
                m.expected,
                100.0 * m.shown as f64 / m.expected as f64,
                m.skipped,
                m.skipped_at_start,
                m.late,
                m.first.as_secs_f64() * 1000.0
            );
        }
        println!(
            "| {} | proxy {}×{} fabriqué en {build:.1} s pour {:.0} s de vidéo ({:.1}× le temps réel) | | | | | |",
            s.name,
            size.0,
            size.1,
            SECONDS + 2.0,
            (SECONDS + 2.0) / build
        );
    }
}
