//! Les proxys : mêmes images aux mêmes instants que la source, plus petites.

mod common;

use common::fixtures;
use kino_core::{Fps, Time};
use kino_media::{frame_at, make_proxy, probe, proxy_size, PROXY_KEYFRAMES};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn out(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-media-proxys");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}

fn build(source: &Path, name: &str, size: (u32, u32)) -> PathBuf {
    let dest = out(name);
    let info = probe(source).unwrap();
    let mut seen = Vec::new();
    make_proxy(source, &info, &dest, size, &AtomicBool::new(false), &mut |p| seen.push(p)).unwrap();
    assert_eq!(seen.last(), Some(&1.0), "la progression finit à 1");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "progression croissante : {seen:?}");
    dest
}

fn close(a: [u8; 4], b: [u8; 4], tolerance: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tolerance)
}

#[test]
fn the_proxy_size_fits_the_long_side_with_even_numbers() {
    assert_eq!(proxy_size(1920, 1080, 960), Some((960, 540)));
    assert_eq!(proxy_size(1080, 1920, 960), Some((540, 960)));
    assert_eq!(proxy_size(3840, 1606, 960), Some((960, 402)));
    assert_eq!(proxy_size(960, 540, 960), None);
    assert_eq!(proxy_size(0, 540, 960), None);
}

#[test]
fn each_proxy_frame_is_the_source_frame_at_the_same_instant() {
    let f = fixtures();
    let proxy = build(&f.lossless, "lossless.mp4", (32, 24));
    let info = probe(&proxy).unwrap();
    assert_eq!((info.width, info.height), (Some(32), Some(24)));
    assert_eq!(info.fps, Some(Fps::new(25, 1)));
    assert!(!info.has_audio(), "pas de son dans un proxy");
    let source = probe(&f.lossless).unwrap();
    for n in [0u32, 1, 2, 13, 24, 37, 49] {
        // Au milieu de l'image n, et juste avant la suivante.
        for t in [n as f64 / 25.0 + 0.02, (n + 1) as f64 / 25.0 - 1e-4] {
            let p = frame_at(&proxy, &info, Time::from_secs(t), None).unwrap().pixel(16, 12);
            let s = frame_at(&f.lossless, &source, Time::from_secs(t), Some((32, 24))).unwrap().pixel(16, 12);
            let expected = [(5 * n) as u8, (250 - 5 * n) as u8, 128, 255];
            assert!(close(s, expected, 2), "source, image {n} : {s:?}");
            assert!(close(p, expected, 6), "proxy, image {n} à {t:.4}s : {p:?} au lieu de {expected:?}");
        }
    }
}

#[test]
fn the_proxy_has_a_keyframe_every_twelve_frames() {
    let proxy = build(&fixtures().lossless, "images-cles.mp4", (32, 24));
    let output = std::process::Command::new(kino_media::ffprobe())
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "frame=key_frame", "-of", "csv=p=0"])
        .arg(&proxy)
        .output()
        .unwrap();
    let flags: Vec<bool> =
        String::from_utf8_lossy(&output.stdout).lines().map(|l| l.trim().split(',').next() == Some("1")).collect();
    assert_eq!(flags.len(), 50, "toutes les images, aucune de plus");
    let keys: Vec<usize> = (0..flags.len()).filter(|&i| flags[i]).collect();
    let every = PROXY_KEYFRAMES as usize;
    assert_eq!(keys, (0..50).step_by(every).collect::<Vec<_>>());
}

#[test]
fn colours_and_rotation_survive_in_the_proxy() {
    let f = fixtures();
    // HD sans étiquette, lue en BT.709 : la couleur reste (208, 64, 32).
    let proxy = build(&f.hd_untagged, "hd.mp4", (960, 540));
    let info = probe(&proxy).unwrap();
    let pixel = frame_at(&proxy, &info, Time::ZERO, None).unwrap().pixel(480, 270);
    assert!(close(pixel, [208, 64, 32, 255], 4), "{pixel:?}");
    // Tournée : le proxy est droit, aux dimensions affichées.
    let source = probe(&f.rotated).unwrap();
    let (w, h) = (source.width.unwrap(), source.height.unwrap());
    let size = proxy_size(w, h, w.max(h) / 2).unwrap();
    let proxy = build(&f.rotated, "tournee.mp4", size);
    let info = probe(&proxy).unwrap();
    assert_eq!((info.width, info.height), (Some(size.0), Some(size.1)));
    let t = Time::from_secs(0.22);
    let p = frame_at(&proxy, &info, t, None).unwrap();
    let s = frame_at(&f.rotated, &source, t, Some(size)).unwrap();
    for (x, y) in [(2, 2), (size.0 / 2, size.1 / 2), (size.0 - 3, size.1 - 3)] {
        assert!(close(p.pixel(x, y), s.pixel(x, y), 8), "({x}, {y}) : {:?} / {:?}", p.pixel(x, y), s.pixel(x, y));
    }
}

#[test]
fn a_cancelled_proxy_leaves_nothing_behind() {
    let f = fixtures();
    let dest = out("annule.mp4");
    let info = probe(&f.lossless).unwrap();
    let err = make_proxy(&f.lossless, &info, &dest, (32, 24), &AtomicBool::new(true), &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("annulé"), "{err}");
    let dir = dest.parent().unwrap();
    let left: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("annule"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    // Pas de proxy pour une image fixe, ni de taille impaire.
    let still = probe(&f.still).unwrap();
    assert!(make_proxy(&f.still, &still, &dest, (20, 14), &AtomicBool::new(false), &mut |_| {}).is_err());
    assert!(make_proxy(&f.lossless, &info, &dest, (33, 24), &AtomicBool::new(false), &mut |_| {}).is_err());
}
