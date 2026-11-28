//! Recadrage vertical (étape 7.6) : un carré qui traverse l'image, puis une coupe vers un carré immobile à gauche.

use kino_analysis::reframe::{reframe_commands, reframed_width, saliency_x, subject_track, ReframeOptions};
use kino_core::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

const W: usize = 320;
const H: usize = 180;

/// Centre x du carré à l'image `i` (25 i/s) : de 60 à 260 px pendant 2 s, puis immobile à 80 px.
fn square_x(i: usize) -> f64 {
    if i < 50 {
        60.0 + 200.0 * i as f64 / 49.0
    } else {
        80.0
    }
}

fn video() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-analysis");
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("carre.mkv");
        let mut child = Process::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}")])
            .args(["-r", "25", "-i", "-", "-c:v", "ffv1", "-pix_fmt", "gray"])
            .arg(&out)
            .stdin(Stdio::piped())
            .spawn()
            .expect("ffmpeg");
        let mut stdin = child.stdin.take().unwrap();
        for i in 0..75 {
            // Le second plan a un fond plus clair : c'est une vraie coupe.
            let background = if i < 50 { 40u8 } else { 110 };
            let cx = square_x(i);
            let frame: Vec<u8> = (0..H)
                .flat_map(|y| {
                    (0..W).map(move |x| {
                        let inside = (x as f64 - cx).abs() < 18.0 && (y as f64 - 90.0).abs() < 18.0;
                        if inside {
                            240
                        } else {
                            background
                        }
                    })
                })
                .collect();
            stdin.write_all(&frame).unwrap();
        }
        drop(stdin);
        assert!(child.wait().unwrap().success());
        out
    })
}

fn project() -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("recadrage"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(W as u32),
        height: Some(H as u32),
        fps: Some(Fps::new(25, 1)),
    })
    .unwrap();
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: video().to_string_lossy().into_owned(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(3.0)),
            width: Some(W as u32),
            height: Some(H as u32),
            fps: Some(Fps::new(25, 1)),
            has_audio: Some(false),
        })
        .unwrap()[0];
    ed.apply(Command::AddClip {
        track_id: v,
        media_id: Some(media),
        source_sequence_id: None,
        generator: None,
        start: Time::ZERO,
        source_in: None,
        duration: Some(Time::from_secs(3.0)),
        audio_track_id: None,
    })
    .unwrap();
    (ed, main)
}

#[test]
fn le_cadre_suit_le_sujet_et_saute_a_la_coupe() {
    let (mut ed, main) = project();
    let options = ReframeOptions::default();
    let samples = subject_track(ed.project(), main, options, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!(samples.len(), 15, "toutes les 0,2 s pendant 3 s");
    for s in &samples {
        let i = (s.time.as_secs() * 25.0).round() as usize;
        let t = s.time.as_secs();
        // Hors des bords de plan (où la moyenne glissante est tronquée), le sujet est trouvé à quelques pixels.
        if (0.6..=1.4).contains(&t) || t >= 2.4 {
            assert!((s.x - square_x(i)).abs() < 20.0, "à {t} s : {} au lieu de {}", s.x, square_x(i));
        }
    }
    let shots: Vec<usize> = samples.iter().map(|s| s.shot).collect();
    assert_eq!(shots.iter().filter(|&&s| s == 0).count(), 10, "la coupe à 2 s change de plan : {shots:?}");

    let (commands, new_seq) = reframe_commands(ed.project(), main, &samples, options).unwrap();
    ed.apply_batch(&commands).unwrap();
    let seq = ed.project().sequence(new_seq).unwrap().clone();
    assert_eq!((seq.settings.width, seq.settings.height), (reframed_width(180, (9, 16)), 180));
    assert_eq!(seq.settings.width, 100);
    let clip = &seq.tracks[0].clips[0];
    assert_eq!(clip.source, Source::Sequence(main));
    let x = |t: f64| match clip.prop("position", Time::from_secs(t)) {
        Some(Value::Point(p)) => p.x,
        other => panic!("{other:?}"),
    };
    // Le cadre (100 px) reste dans l'image (320 px) : décalage entre −110 et 110.
    for k in 0..15 {
        assert!(x(0.2 * k as f64).abs() <= 110.0);
    }
    // Sujet à 160 px (milieu de la traversée, 1 s) : presque pas de décalage ; à 80 px après la coupe : +80.
    assert!(x(1.0).abs() < 20.0, "{}", x(1.0));
    assert!((x(2.6) - 80.0).abs() < 15.0, "{}", x(2.6));
    // Un seul Ctrl+Z enlève tout.
    assert!(ed.undo());
    assert!(ed.project().sequence(new_seq).is_none());
}

#[test]
fn refus_et_saillance_seule() {
    let (ed, main) = project();
    let wide = ReframeOptions { aspect: (21, 9), ..ReframeOptions::default() };
    let samples = vec![];
    let e = reframe_commands(ed.project(), main, &samples, wide).unwrap_err();
    assert!(e.contains("pas plus étroit"), "{e}");
    // Une image unie : pas de sujet.
    assert_eq!(saliency_x(&[0.5; 64 * 36], None, 64, 36), None);
    // Un point clair à droite.
    let mut g = vec![0.0f32; 64 * 36];
    for y in 15..20 {
        for x in 48..53 {
            g[y * 64 + x] = 1.0;
        }
    }
    let x = saliency_x(&g, None, 64, 36).unwrap();
    assert!((x - 50.5).abs() < 2.0, "{x}");
}
