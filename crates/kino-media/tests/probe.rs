mod common;

use common::{fixtures, H, W};
use kino_core::{Fps, MediaKind, Time};
use kino_media::{probe, MediaError};

#[test]
fn video_with_sound() {
    let info = probe(&fixtures().lossless).unwrap();
    assert_eq!(info.kind, MediaKind::Video);
    assert_eq!((info.width, info.height), (Some(W), Some(H)));
    assert_eq!(info.fps, Some(Fps::new(25, 1)));
    assert_eq!(info.audio_channels, Some(1));
    let d = info.duration.unwrap().as_secs();
    assert!((d - 2.0).abs() < 0.05, "durée {d}");
}

#[test]
fn video_without_sound() {
    let info = probe(&fixtures().h264).unwrap();
    assert_eq!(info.kind, MediaKind::Video);
    assert!(!info.has_audio());
    let d = info.duration.unwrap().as_secs();
    assert!((d - 12.0 / 25.0).abs() < 0.05, "durée {d}");
}

#[test]
fn rotation_swaps_dimensions() {
    let info = probe(&fixtures().rotated).unwrap();
    assert_eq!((info.width, info.height), (Some(H), Some(W)));
}

#[test]
fn still_image() {
    let info = probe(&fixtures().still).unwrap();
    assert_eq!(info.kind, MediaKind::Image);
    assert_eq!((info.width, info.height), (Some(40), Some(30)));
    assert_eq!((info.duration, info.fps, info.has_audio()), (None, None, false));
}

#[test]
fn sound_only() {
    let info = probe(&fixtures().tone).unwrap();
    assert_eq!(info.kind, MediaKind::Audio);
    assert_eq!((info.width, info.height, info.fps), (None, None, None));
    assert!(info.has_audio());
    assert_eq!(info.duration, Some(Time::from_secs(1.0)));
}

#[test]
fn missing_and_unreadable_files() {
    let missing = fixtures().still.with_file_name("absent.mp4");
    assert!(matches!(probe(&missing), Err(MediaError::FileNotFound(_))));

    let text = fixtures().still.with_file_name("pas-un-media.txt");
    std::fs::write(&text, "bonjour").unwrap();
    let e = probe(&text).unwrap_err();
    assert!(matches!(e, MediaError::ToolFailed { .. } | MediaError::Invalid { .. }), "{e}");
}
