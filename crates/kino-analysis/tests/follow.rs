//! Le suivi d'un clip de la timeline sur une vraie vidéo (fabriquée par le
//! test avec ffmpeg, sans perte), puis appliqué : un titre qui suit l'objet,
//! la stabilisation du clip, un masque qui le suit.

use kino_analysis::{apply, track_clip, Target, TrackRequest, TrackerOptions};
use kino_core::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

const W: usize = 200;
const H: usize = 150;
const FRAMES: usize = 30;

/// Centre de l'objet à l'image `i` de la vidéo (30 i/s), en pixels du média.
fn path(i: usize) -> (f64, f64) {
    (50.0 + 3.1 * i as f64, 60.0 + 12.0 * (i as f64 * 0.15).sin())
}

fn pixel(x: f64, y: f64, (cx, cy): (f64, f64)) -> u8 {
    let mut v = 0.3 + 0.05 * (0.07 * x).sin() * (0.05 * y).cos();
    let (dx, dy) = (x - cx, y - cy);
    let d2 = dx * dx + dy * dy;
    if d2 < 400.0 {
        v += (1.0 - d2 / 400.0) * 0.3 * (0.45 * dx).sin() * (0.35 * dy + 1.0).cos();
    }
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Une seconde de vidéo FFV1 (sans perte) : l'objet suit `path`.
fn video() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-analysis");
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("objet.mkv");
        let mut child = Process::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}")])
            .args(["-r", "30", "-i", "-", "-c:v", "ffv1", "-pix_fmt", "gray"])
            .arg(&out)
            .stdin(Stdio::piped())
            .spawn()
            .expect("ffmpeg");
        let mut stdin = child.stdin.take().unwrap();
        for i in 0..FRAMES {
            let frame: Vec<u8> = (0..H).flat_map(|y| (0..W).map(move |x| pixel(x as f64, y as f64, path(i)))).collect();
            stdin.write_all(&frame).unwrap();
        }
        drop(stdin);
        assert!(child.wait().unwrap().success());
        out
    })
}

/// Séquence 400×300 à 30 i/s : V1 la vidéo (agrandie ×2, décalée), V2 un titre.
fn project() -> (Editor, Id, Id) {
    let mut ed = Editor::new(Project::new("suivi"));
    let main = ed.project().main().id;
    ed.apply(Command::SetSequence {
        sequence_id: main,
        name: None,
        width: Some(400),
        height: Some(300),
        fps: Some(Fps::new(30, 1)),
    })
    .unwrap();
    let media = ed
        .apply(Command::ImportMedia {
            path: video().to_string_lossy().into_owned(),
            kind: MediaKind::Video,
            duration: Some(Time::from_secs(1.0)),
            width: Some(W as u32),
            height: Some(H as u32),
            fps: Some(Fps::new(30, 1)),
            has_audio: Some(false),
        })
        .unwrap()[0];
    let v1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let v2 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: v1,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    for (name, value) in [("scale", Point { x: 2.0, y: 2.0 }), ("position", Point { x: 10.0, y: -5.0 })] {
        ed.apply(Command::SetClipProp { clip_id: clip, name: name.into(), value: Value::Point(value) }).unwrap();
    }
    let title = ed
        .apply(Command::AddClip {
            track_id: v2,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Text),
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(1.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    (ed, clip, title)
}

/// Le centre de l'objet dans la séquence : centre + position + 2 × (média − moitié du média).
fn on_screen(i: usize) -> Point {
    let (x, y) = path(i);
    Point { x: 200.0 + 10.0 + 2.0 * (x - 100.0), y: 150.0 - 5.0 + 2.0 * (y - 75.0) }
}

fn request(clip: Id) -> TrackRequest {
    TrackRequest {
        clip_id: clip,
        at: Time::ZERO,
        point: on_screen(0),
        until: Time::from_secs(1.0),
        options: TrackerOptions { patch: 10, search: 12, min_score: 0.5 },
    }
}

fn point(v: &Value) -> Point {
    match v {
        Value::Point(p) => *p,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_object_is_followed_on_screen_frame_by_frame() {
    let (ed, clip, _) = project();
    let mut progress = Vec::new();
    let track = track_clip(ed.project(), &request(clip), &AtomicBool::new(false), &mut |p| progress.push(p)).unwrap();
    assert_eq!(track.samples.len(), FRAMES);
    assert_eq!(track.lost_at, None);
    for (i, s) in track.samples.iter().enumerate() {
        assert_eq!(s.time, Fps::new(30, 1).frames_to_time(i as i64));
        let want = on_screen(i);
        // 0,25 pixel du média = 0,5 pixel de la séquence (agrandie deux fois).
        assert!(
            (s.sequence.x - want.x).hypot(s.sequence.y - want.y) < 0.5,
            "image {i} : {:?} au lieu de {want:?}",
            s.sequence
        );
    }
    assert_eq!(progress.last(), Some(&1.0));
}

#[test]
fn applied_to_a_title_a_mask_or_the_clip_itself() {
    let (mut ed, clip, title) = project();
    let track = track_clip(ed.project(), &request(clip), &AtomicBool::new(false), &mut |_| {}).unwrap();

    // Le titre suit l'objet : il garde son écart du départ (il était au centre).
    let cmds = apply(ed.project(), &track, Target::Clip(title)).unwrap();
    ed.apply_batch(&cmds).unwrap();
    let t = ed.project().clip(title).unwrap().clone();
    let moved = sub(on_screen(20), on_screen(0));
    let at = point(&t.prop("position", Fps::new(30, 1).frames_to_time(20)).unwrap());
    assert!((at.x - moved.x).hypot(at.y - moved.y) < 0.5, "{at:?} au lieu de {moved:?}");

    // Un masque sur la vidéo suit l'objet dans le calque.
    let mask = ed
        .apply(Command::AddMask {
            clip_id: clip,
            shape: MaskShape::Ellipse,
            mode: Default::default(),
            inverted: false,
            props: Default::default(),
        })
        .unwrap()[0];
    let cmds = apply(ed.project(), &track, Target::Mask { clip_id: clip, mask_id: mask }).unwrap();
    ed.apply_batch(&cmds).unwrap();
    let m = ed.project().clip(clip).unwrap().masks[0].clone();
    let c = point(&m.prop("center", Fps::new(30, 1).frames_to_time(20)).unwrap());
    let want = Point { x: path(20).0 - path(0).0, y: path(20).1 - path(0).1 };
    assert!((c.x - want.x).hypot(c.y - want.y) < 0.25, "{c:?} au lieu de {want:?}");

    // Stabilisé : l'objet reste à l'écran là où il était à la première image.
    let cmds = apply(ed.project(), &track, Target::Stabilize).unwrap();
    ed.apply_batch(&cmds).unwrap();
    let v = ed.project().clip(clip).unwrap().clone();
    for i in [10, 29] {
        let local = Fps::new(30, 1).frames_to_time(i as i64);
        let (x, y) = path(i);
        let seen =
            kino_analysis::geometry::layer_to_sequence(&v, local, Point { x: x - 100.0, y: y - 75.0 }, (400.0, 300.0));
        let start = on_screen(0);
        assert!((seen.x - start.x).hypot(seen.y - start.y) < 0.5, "image {i} : {seen:?} au lieu de {start:?}");
    }
    // Une seule étape d'annulation par application.
    assert!(ed.undo());
    assert!(ed.project().clip(clip).unwrap().props.get("position").is_some_and(|p| matches!(p, Param::Static(_))));
}

#[test]
fn backward_cancelled_and_refused() {
    let (ed, clip, title) = project();
    // À rebours, depuis la dernière image.
    let mut req = request(clip);
    req.at = Fps::new(30, 1).frames_to_time(29);
    req.point = on_screen(29);
    req.until = Time::ZERO;
    let track = track_clip(ed.project(), &req, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!(track.samples.len(), FRAMES);
    let last = track.samples.last().unwrap();
    assert_eq!(last.time, Time::ZERO);
    assert!((last.sequence.x - on_screen(0).x).hypot(last.sequence.y - on_screen(0).y) < 0.5, "{last:?}");
    // Arrêté tout de suite : la première image seulement.
    let track = track_clip(ed.project(), &request(clip), &AtomicBool::new(true), &mut |_| {}).unwrap();
    assert!(track.cancelled && track.samples.len() == 1);
    // Un titre n'est pas une vidéo ; un instant hors du clip ; un clip ne se suit pas lui-même.
    let mut req = request(title);
    assert!(track_clip(ed.project(), &req, &AtomicBool::new(false), &mut |_| {})
        .unwrap_err()
        .contains("pas une vidéo"));
    req.clip_id = clip;
    req.at = Time::from_secs(3.0);
    assert!(track_clip(ed.project(), &req, &AtomicBool::new(false), &mut |_| {}).unwrap_err().contains("hors du clip"));
    let track = track_clip(ed.project(), &request(clip), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(apply(ed.project(), &track, Target::Clip(clip)).unwrap_err().contains("stabilize"));
}

fn sub(a: Point, b: Point) -> Point {
    Point { x: a.x - b.x, y: a.y - b.y }
}
