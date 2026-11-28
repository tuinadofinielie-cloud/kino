//! Changements de plan (étape 7.3) : une vidéo à trois plans connus, faite par FFmpeg.

use kino_analysis::scene::{cut_commands, distance, histogram, sequence_cuts, CutDetector, SceneOptions};
use kino_core::*;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

/// 5 s à 25 i/s : une mire qui bouge (0–2 s), des barres (2–3,6 s), un bleu uni (3,6–5 s). Des durées en
/// images entières : sinon FFmpeg arrondit le changement de plan à l'image.
fn video() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-analysis");
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("plans.mkv");
        let status = Process::new("ffmpeg")
            .args(["-v", "error", "-y"])
            .args(["-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2"])
            .args(["-f", "lavfi", "-i", "smptebars=s=160x90:r=25:d=1.6"])
            .args(["-f", "lavfi", "-i", "color=c=0x3060a0:s=160x90:r=25:d=1.4"])
            .args(["-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0", "-c:v", "ffv1"])
            .arg(&out)
            .status()
            .expect("ffmpeg");
        assert!(status.success());
        out
    })
}

fn project(start: f64, source_in: f64) -> (Editor, Id, Id) {
    let mut ed = Editor::new(Project::new("plans"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: None,
        height: None,
        fps: Some(Fps::new(25, 1)),
    })
    .unwrap();
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: video().to_string_lossy().into_owned(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(5.0)),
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
            start: Time::from_secs(start),
            source_in: Some(Time::from_secs(source_in)),
            duration: Some(Time::from_secs(5.0 - source_in)),
            audio_track_id: None,
        })
        .unwrap()[0];
    (ed, main, clip)
}

fn times(cuts: &[kino_analysis::scene::Cut]) -> Vec<f64> {
    cuts.iter().map(|c| c.time.as_secs()).collect()
}

#[test]
fn les_deux_coupes_sont_trouvees_a_l_image_pres_et_rien_d_autre() {
    let (ed, main, clip) = project(1.0, 0.6);
    let mut seen = 0.0f32;
    let cuts =
        sequence_cuts(ed.project(), main, SceneOptions::default(), &AtomicBool::new(false), &mut |p| seen = p).unwrap();
    // La source commence à 0,6 s et le clip à 1 s : coupes de la source à 2 et 3,6 s → 2,4 et 4 s.
    assert_eq!(times(&cuts), [2.4, 4.0], "{cuts:?}");
    assert!(cuts.iter().all(|c| c.clip_id == clip && c.score > 0.3));
    assert!((seen - 1.0).abs() < 1e-3, "progression finale {seen}");

    // Couper : trois plans, chacun avec sa source.
    let mut ed = ed;
    ed.apply_batch(&cut_commands(main, &cuts, false)).unwrap();
    let clips = &ed.project().main().tracks[0].clips;
    let layout: Vec<(f64, f64)> = clips.iter().map(|c| (c.start.as_secs(), c.source_in.as_secs())).collect();
    assert_eq!(layout, [(1.0, 0.6), (2.4, 2.0), (4.0, 3.6)]);
    assert!(ed.undo());

    // Ou des repères.
    ed.apply_batch(&cut_commands(main, &cuts, true)).unwrap();
    let markers: Vec<f64> = ed.project().main().markers.iter().map(|m| m.time.as_secs()).collect();
    assert_eq!(markers, [2.4, 4.0]);
}

#[test]
fn un_clip_accelere_garde_ses_coupes_au_bon_endroit() {
    let (mut ed, main, clip) = project(0.0, 0.0);
    ed.apply(Command::SetClipSpeed { clip_id: clip, speed: Speed::from_ratio(2.0), keep_duration: false }).unwrap();
    let cuts =
        sequence_cuts(ed.project(), main, SceneOptions::default(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!(times(&cuts), [1.0, 1.8], "{cuts:?}");
}

#[test]
fn detecteur_seul() {
    let flat = |v: u8| histogram(&[v, v, v, 255].repeat(100));
    assert_eq!(distance(&flat(10), &flat(10)), 0.0);
    assert!((distance(&flat(10), &flat(240)) - 1.0 / 3.0).abs() < 1e-6, "seule la luminance change");
    let o = SceneOptions { threshold: 0.2, min_shot: Time::from_secs(1.0) };
    let mut d = CutDetector::new(o);
    let t = |s: f64| Time::from_secs(s);
    assert_eq!(d.push(t(0.0), flat(10)), None);
    assert_eq!(d.push(t(0.04), flat(10)), None);
    assert!(d.push(t(1.2), flat(240)).is_some());
    // Trop tôt après la coupe précédente : ignoré.
    assert_eq!(d.push(t(1.6), flat(10)), None);
}
