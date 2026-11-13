mod common;

use common::{fixtures, H, W};
use kino_core::{Fps, Time};
use kino_media::{frame_at, probe, ColorMatrix, Frame, MediaError};

fn at_frame(n: i64, fraction: f64) -> Time {
    Time(Fps::new(25, 1).frames_to_time(n).0 + Time::from_secs(fraction / 25.0).0)
}

/// Toutes les images de la vidéo test ont une couleur unie : on lit le centre.
fn red(frame: &Frame) -> u8 {
    frame.pixel(frame.width / 2, frame.height / 2)[0]
}

#[test]
fn lossless_frame_n_is_exactly_frame_n() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    for n in 0..50 {
        // Pile au début de l'image n, puis presque à la fin : toujours l'image n.
        for fraction in [0.0, 0.9] {
            if fraction > 0.0 && n % 7 != 0 {
                continue; // un échantillon suffit, chaque appel lance ffmpeg
            }
            let frame = frame_at(path, &info, at_frame(n, fraction), None).unwrap();
            assert_eq!((frame.width, frame.height), (W, H));
            assert_eq!(frame.byte_size(), (W * H * 4) as usize);
            let expected = [5 * n as u8, 250 - 5 * n as u8, 128, 255];
            for (x, y) in [(0, 0), (W - 1, H - 1), (W / 2, H / 3)] {
                assert_eq!(frame.pixel(x, y), expected, "image {n} (+{fraction}), pixel ({x}, {y})");
            }
        }
    }
}

#[test]
fn h264_frames_land_on_the_right_image() {
    let path = &fixtures().h264;
    let info = probe(path).unwrap();
    for n in 0..12 {
        let frame = frame_at(path, &info, at_frame(n, 0.5), None).unwrap();
        // H.264 abîme un peu les couleurs : on cherche l'image test la plus
        // proche (les rouges sont espacés de 20).
        let r = red(&frame) as i64;
        let closest = (0..12).min_by_key(|k| (r - 20 * k).abs()).unwrap();
        assert_eq!(closest, n, "image {n} : rouge lu {r}");
        assert!((r - 20 * n).abs() <= 6, "image {n} : rouge {r} trop loin de {}", 20 * n);
    }
}

#[test]
fn past_the_end_gives_last_frame() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let end = info.duration.unwrap();
    for t in [end, Time(end.0 + Time::from_secs(1.0 / 25.0).0)] {
        let frame = frame_at(path, &info, t, None).unwrap();
        assert_eq!(frame.pixel(0, 0)[0], 5 * 49, "à {:.3}s", t.as_secs());
    }
}

#[test]
fn resize() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let frame = frame_at(path, &info, at_frame(10, 0.0), Some((32, 20))).unwrap();
    assert_eq!((frame.width, frame.height, frame.byte_size()), (32, 20, 32 * 20 * 4));
    // Une couleur unie reste la même après redimensionnement.
    assert_eq!(frame.pixel(16, 10), [50, 200, 128, 255]);
}

#[test]
fn rotated_video_comes_out_upright() {
    let path = &fixtures().rotated;
    let info = probe(path).unwrap();
    let frame = frame_at(path, &info, at_frame(3, 0.5), None).unwrap();
    assert_eq!((frame.width, frame.height), (H, W));
}

#[test]
fn still_image_at_any_time() {
    let path = &fixtures().still;
    let info = probe(path).unwrap();
    for secs in [0.0, 3.7, 1000.0] {
        let frame = frame_at(path, &info, Time::from_secs(secs), None).unwrap();
        assert_eq!((frame.width, frame.height), (40, 30));
        for (x, y) in [(0, 0), (39, 29), (10, 20)] {
            assert_eq!(frame.pixel(x, y), [6 * x as u8, 8 * y as u8, 200, 255], "pixel ({x}, {y}) à {secs}s");
        }
    }
    let small = frame_at(path, &info, Time::ZERO, Some((20, 15))).unwrap();
    assert_eq!((small.width, small.height), (20, 15));
}

#[test]
fn bad_requests_are_refused() {
    let f = fixtures();
    let video = probe(&f.lossless).unwrap();
    let invalid = |r: Result<Frame, MediaError>| matches!(r, Err(MediaError::Invalid { .. }));
    assert!(invalid(frame_at(&f.lossless, &video, Time::from_secs(-1.0), None)));
    assert!(invalid(frame_at(&f.lossless, &video, Time::ZERO, Some((0, 10)))));
    let sound = probe(&f.tone).unwrap();
    assert!(invalid(frame_at(&f.tone, &sound, Time::ZERO, None)));
}

#[test]
fn untagged_hd_video_is_decoded_as_bt709() {
    let path = &fixtures().hd_untagged;
    let info = probe(path).unwrap();
    let color = info.color.unwrap();
    assert_eq!((color.matrix, color.full_range, color.tagged), (ColorMatrix::Bt709, false, false));
    let frame = frame_at(path, &info, Time::ZERO, Some((64, 36))).unwrap();
    let [r, g, b, a] = frame.pixel(32, 18);
    // En BT.601 (le défaut de ffmpeg), on lirait environ (194, 49, 32).
    for (got, want) in [(r, 208), (g, 64), (b, 32)] {
        assert!(got.abs_diff(want) <= 4, "lu ({r}, {g}, {b}), attendu (208, 64, 32)");
    }
    assert_eq!(a, 255);
}
