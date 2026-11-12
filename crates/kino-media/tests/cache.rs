mod common;

use common::{fixtures, H, W};
use kino_core::{Fps, Time};
use kino_media::{probe, CacheStats, FrameCache};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const FRAME_BYTES: usize = (W * H * 4) as usize;

fn frame(n: i64) -> Time {
    Fps::new(25, 1).frames_to_time(n)
}

fn stats(hits: u64, misses: u64) -> CacheStats {
    CacheStats { hits, misses }
}

#[test]
fn same_image_is_decoded_once() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let mut cache = FrameCache::new(10 * FRAME_BYTES);
    let a = cache.frame_at(path, &info, frame(4), None).unwrap();
    let b = cache.frame_at(path, &info, frame(4), None).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    // Un autre instant à l'intérieur de la même image : même entrée.
    let inside = Time(frame(4).0 + Time::from_secs(0.02).0);
    cache.frame_at(path, &info, inside, None).unwrap();
    assert_eq!(cache.stats(), stats(2, 1));
    assert_eq!((cache.len(), cache.bytes_used()), (1, FRAME_BYTES));
}

#[test]
fn requested_size_is_part_of_the_key() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let mut cache = FrameCache::new(10 * FRAME_BYTES);
    let full = cache.frame_at(path, &info, frame(2), None).unwrap();
    let small = cache.frame_at(path, &info, frame(2), Some((16, 12))).unwrap();
    assert_eq!((full.width, small.width), (W, 16));
    assert_eq!(cache.stats(), stats(0, 2));
    assert_eq!(cache.bytes_used(), FRAME_BYTES + 16 * 12 * 4);
}

#[test]
fn modified_file_is_decoded_again() {
    // Copie à part : les autres tests lisent l'original en même temps.
    let original = &fixtures().still;
    let path = original.with_file_name("still-modifiee.png");
    std::fs::copy(original, &path).unwrap();
    let info = probe(&path).unwrap();
    let mut cache = FrameCache::new(10 * FRAME_BYTES);
    cache.frame_at(&path, &info, Time::ZERO, None).unwrap();
    cache.frame_at(&path, &info, Time::ZERO, None).unwrap();
    assert_eq!(cache.stats(), stats(1, 1));

    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();
    drop(file);
    cache.frame_at(&path, &info, Time::ZERO, None).unwrap();
    assert_eq!(cache.stats(), stats(1, 2));
}

#[test]
fn budget_evicts_least_recently_used() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let mut cache = FrameCache::new(3 * FRAME_BYTES);
    for n in [0, 1, 2] {
        cache.frame_at(path, &info, frame(n), None).unwrap();
    }
    cache.frame_at(path, &info, frame(0), None).unwrap(); // 0 redevient la plus récente
    cache.frame_at(path, &info, frame(3), None).unwrap(); // évince 1, la plus ancienne
    assert_eq!(cache.stats(), stats(1, 4));
    assert_eq!((cache.len(), cache.bytes_used()), (3, 3 * FRAME_BYTES));

    cache.frame_at(path, &info, frame(0), None).unwrap();
    assert_eq!(cache.stats(), stats(2, 4), "0 aurait dû rester");
    cache.frame_at(path, &info, frame(1), None).unwrap();
    assert_eq!(cache.stats(), stats(2, 5), "1 aurait dû partir");
    assert!(cache.bytes_used() <= 3 * FRAME_BYTES);
}

#[test]
fn frame_larger_than_budget_is_returned_but_not_kept() {
    let path = &fixtures().lossless;
    let info = probe(path).unwrap();
    let mut cache = FrameCache::new(FRAME_BYTES / 2);
    let f = cache.frame_at(path, &info, frame(0), None).unwrap();
    assert_eq!(f.width, W);
    assert!(cache.is_empty());
    assert_eq!(cache.bytes_used(), 0);
}
