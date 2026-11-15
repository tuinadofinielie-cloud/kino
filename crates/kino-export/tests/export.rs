//! Export : le critère du jalon (60 s, nombre d'images, clap synchronisé à
//! moins d'une image), l'annulation, l'audio seul, les suites d'images, les refus.

use kino_core::*;
use kino_export::{
    encoder_works, export, preset, usable_encoders, ExportError, ExportRequest, Exported, Stage, VideoCodec, PRESETS,
};
use kino_render::{EffectRegistry, Gpu};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new().expect("l'export a besoin d'une carte graphique ou du rendu logiciel du système"))
}

fn registry() -> &'static EffectRegistry {
    static REGISTRY: OnceLock<EffectRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| EffectRegistry::builtin().0)
}

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("kino-export-tests-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
}

/// 60 s, 320×180 à 30 i/s, son mono 48 kHz : tout noir et silencieux, sauf
/// l'image 450 (15 s) toute blanche et un bip de 1 kHz qui commence pile à 15 s.
fn clap() -> &'static Path {
    static CLAP: OnceLock<PathBuf> = OnceLock::new();
    CLAP.get_or_init(|| {
        let path = dir().join("clap.mkv");
        let status = std::process::Command::new(kino_media::ffmpeg())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=black:s=320x180:r=30:d=60"])
            .args(["-f", "lavfi", "-i", "aevalsrc='0.9*sin(2*PI*1000*t)*between(t,15,15+1/30)':s=48000:d=60"])
            .args(["-vf", "drawbox=x=0:y=0:w=iw:h=ih:color=white:t=fill:enable='eq(n,450)'"])
            .args(["-c:v", "ffv1", "-c:a", "pcm_s16le"])
            .arg(&path)
            .status()
            .expect("ffmpeg introuvable");
        assert!(status.success(), "fabrication du clap");
        path
    })
}

/// Séquence 320×180 à 30 i/s ; le clap posé à 3 s, pris à partir de 1 s, sur 57 s :
/// elle dure 60 s et le clap y tombe à 17 s (image 510).
fn clap_project() -> Editor {
    let mut ed = Editor::new(Project::new("clap"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence { sequence_id: main, name: None, width: Some(320), height: Some(180), fps: None })
        .unwrap();
    let path = clap().to_string_lossy().into_owned();
    let info = kino_media::probe(clap()).unwrap();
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
    let video = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let audio = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    ed.apply(Command::AddClip {
        track_id: video,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: secs(3.0),
        source_in: Some(secs(1.0)),
        duration: Some(secs(57.0)),
        audio_track_id: Some(audio),
    })
    .unwrap();
    ed
}

fn request(preset: &str, path: PathBuf) -> ExportRequest {
    ExportRequest { sequence_id: None, preset: preset.into(), path, range: None, encoder: None }
}

fn run(ed: &Editor, request: &ExportRequest) -> Result<Exported, ExportError> {
    export(gpu(), ed.project(), registry(), request, &AtomicBool::new(false), &mut |_| {})
}

#[test]
fn the_milestone_criterion_sixty_seconds_with_a_clap_in_sync() {
    let ed = clap_project();
    let out = dir().join("clap-export.mp4");
    let mut stages = Vec::new();
    let done = export(
        gpu(),
        ed.project(),
        registry(),
        &request("youtube_1080p", out.clone()),
        &AtomicBool::new(false),
        &mut |p| {
            if stages.last() != Some(&p.stage) {
                stages.push(p.stage);
            }
        },
    )
    .unwrap();
    assert_eq!(stages, vec![Stage::Sound, Stage::Pictures, Stage::Finishing]);
    assert_eq!((done.frames, done.duration, done.width, done.height), (1800, secs(60.0), 1920, 1080));
    assert!(done.warnings.is_empty(), "{:?}", done.warnings);
    assert!(!out.with_file_name("clap-export.partiel.mp4").exists());
    eprintln!("export de 60 s en {:.1} s avec {:?}", done.seconds, done.encoder);

    // Relu par ffmpeg : 1 800 images à 30 i/s, 60 s.
    let info = kino_media::probe(&out).unwrap();
    assert_eq!(info.fps, Some(Fps::new(30, 1)));
    assert_eq!((info.width, info.height), (Some(1920), Some(1080)));
    let duration = info.duration.unwrap().as_secs();
    assert!((duration - 60.0).abs() < 0.05, "durée {duration}");
    let mut stream = kino_media::VideoStream::open(&out, &info, Time::ZERO, Some((32, 18))).unwrap();
    let (mut count, mut bright) = (0, Vec::new());
    while let Some((_, frame)) = stream.next_frame().unwrap() {
        if frame.pixel(16, 9)[0] > 128 {
            bright.push(count);
        }
        count += 1;
    }
    assert_eq!(count, 1800, "nombre d'images");
    assert_eq!(bright, vec![510], "l'image blanche doit être la 510 (17 s)");

    // Le bip : son début à moins d'une image de l'image blanche.
    let sound = kino_media::audio(&out, &info, Time::ZERO, secs(60.0), 48_000, 1).unwrap();
    let first = sound.samples.iter().position(|s| s.abs() > 0.3).expect("bip introuvable");
    let gap = first as f64 / 48_000.0 - 17.0;
    eprintln!("décalage du son : {:.2} ms", gap * 1000.0);
    assert!(gap.abs() < 1.0 / 30.0, "son décalé de {:.1} ms", gap * 1000.0);
    let tail = &sound.samples[(17.2 * 48_000.0) as usize..];
    assert!(tail.iter().all(|s| s.abs() < 0.05), "un seul bip");
}

#[test]
fn a_cancelled_export_leaves_nothing_and_keeps_the_old_file() {
    let ed = clap_project();
    let out = dir().join("annule.mp4");
    std::fs::write(&out, b"ancien fichier").unwrap();
    let cancel = AtomicBool::new(false);
    let result = export(gpu(), ed.project(), registry(), &request("youtube_1080p", out.clone()), &cancel, &mut |p| {
        if p.stage == Stage::Pictures && p.done == 20 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(result.unwrap_err(), ExportError::Cancelled);
    assert_eq!(std::fs::read(&out).unwrap(), b"ancien fichier");
    assert!(!out.with_file_name("annule.partiel.mp4").exists(), "fichier provisoire resté");
    assert!(!out.with_file_name("annule.partiel-son.wav").exists(), "son provisoire resté");
}

#[test]
fn audio_only_is_the_exact_mix() {
    let ed = clap_project();
    let out = dir().join("son.wav");
    let mut req = request("audio_only", out.clone());
    req.range = Some((secs(16.5), secs(18.0)));
    let done = run(&ed, &req).unwrap();
    assert_eq!((done.frames, done.duration, done.encoder.as_deref()), (0, secs(1.5), None));
    let info = kino_media::probe(&out).unwrap();
    let sound = kino_media::audio(&out, &info, Time::ZERO, secs(1.5), 48_000, 2).unwrap();
    assert_eq!(sound.frames(), 72_000);
    // Le bip commence pile 0,5 s après le début de la plage.
    let first = sound.samples.chunks(2).position(|lr| lr[0].abs() > 0.01).unwrap();
    assert!((first as i64 - 24_000).abs() <= 1, "bip à l'échantillon {first}");
}

#[test]
fn a_png_sequence_has_one_file_per_frame() {
    let ed = clap_project();
    let out = dir().join("images");
    let mut req = request("png_sequence", out.clone());
    req.range = Some((secs(16.9), secs(17.1)));
    let done = run(&ed, &req).unwrap();
    // De l'image 507 (16,9 s) à l'image 513 non comprise.
    assert_eq!(done.frames, 6);
    let mut names: Vec<String> =
        std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names.len(), 6);
    assert_eq!(names[0], "frame_000000.png");
    // La quatrième est le clap (image 510).
    let white = kino_render::read_png(&out.join("frame_000003.png")).unwrap();
    let black = kino_render::read_png(&out.join("frame_000002.png")).unwrap();
    assert_eq!((white.pixel(5, 5), black.pixel(5, 5)), ([255, 255, 255, 255], [0, 0, 0, 255]));
}

#[test]
fn wrong_requests_are_refused_before_any_work() {
    let ed = clap_project();
    let refused = |req: ExportRequest| match run(&ed, &req) {
        Err(ExportError::Invalid(m)) => m,
        other => panic!("refus attendu, pas {other:?}"),
    };
    assert!(refused(request("dvd", dir().join("a.mp4"))).contains("youtube_1080p"));
    assert!(refused(request("youtube_1080p", dir().join("a.mov"))).contains(".mp4"));
    let mut req = request("youtube_1080p", dir().join("a.mp4"));
    req.encoder = Some("prores_ks".into());
    assert!(refused(req.clone()).contains("libx264"));
    req.encoder = None;
    req.range = Some((secs(5.0), secs(5.0)));
    assert!(refused(req).contains("plage vide"));
    let empty = Editor::new(Project::new("vide"));
    assert!(matches!(run(&empty, &request("youtube_1080p", dir().join("v.mp4"))), Err(ExportError::Invalid(_))));
}

#[test]
fn encoders_are_tried_not_trusted() {
    // Le repli logiciel marche toujours ; un nom inventé jamais.
    assert!(encoder_works("libx264"));
    assert!(!encoder_works("encodeur_imaginaire"));
    let h264 = usable_encoders(VideoCodec::H264);
    assert_eq!(h264.last(), Some(&"libx264"));
    eprintln!("H.264 utilisables ici : {h264:?} ; H.265 : {:?}", usable_encoders(VideoCodec::H265));
    assert!(PRESETS.iter().all(|p| preset(p.id).is_some() && !p.description.is_empty()));
}
