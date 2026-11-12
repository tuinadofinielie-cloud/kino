mod common;

use common::fixtures;
use kino_core::Time;
use kino_media::{audio, probe, AudioBuffer, MediaError};
use std::path::Path;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Raccourci : analyse le fichier puis extrait le son.
fn sound(path: &Path, start: f64, duration: f64, rate: u32, channels: u16) -> Result<AudioBuffer, MediaError> {
    let info = probe(path)?;
    audio(path, &info, secs(start), secs(duration), rate, channels)
}

fn peak(buf: &AudioBuffer) -> f32 {
    buf.samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

fn left(buf: &AudioBuffer) -> Vec<f32> {
    buf.samples.iter().step_by(buf.channels as usize).copied().collect()
}

/// Passages de négatif à positif : un par période.
fn rising_crossings(samples: &[f32]) -> usize {
    samples.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
}

#[test]
fn resampled_stereo_keeps_pitch_and_length() {
    // Source : mono 44,1 kHz ; on demande du stéréo 48 kHz.
    let buf = sound(&fixtures().tone, 0.25, 0.5, 48_000, 2).unwrap();
    assert_eq!((buf.sample_rate, buf.channels), (48_000, 2));
    assert_eq!(buf.frames(), 24_000);
    assert_eq!(buf.duration(), secs(0.5));
    // Le mono est copié sur les deux canaux.
    assert!(buf.samples.as_chunks::<2>().0.iter().all(|[l, r]| l == r));
    // 440 Hz pendant 0,5 s : 220 périodes.
    let periods = rising_crossings(&left(&buf));
    assert!((218..=222).contains(&periods), "{periods} périodes au lieu de 220");
    // Le générateur sine de FFmpeg sort à 1/8 d'amplitude ; le passage en
    // stéréo ne doit pas l'atténuer (0,088 si FFmpeg appliquait −3 dB).
    let stereo = peak(&buf);
    let mono = peak(&sound(&fixtures().tone, 0.25, 0.5, 48_000, 1).unwrap());
    assert!((stereo - mono).abs() < 0.002, "stéréo {stereo}, mono {mono}");
    assert!((0.12..0.13).contains(&mono), "crête {mono}");
}

#[test]
fn past_the_end_is_silence() {
    // Le son dure 1 s : de 0,75 à 1,25 s, la seconde moitié est vide.
    let buf = sound(&fixtures().tone, 0.75, 0.5, 48_000, 1).unwrap();
    assert_eq!(buf.frames(), 24_000);
    let (head, tail) = buf.samples.split_at(12_000);
    assert!(head[..11_000].iter().any(|s| s.abs() > 0.1));
    assert!(tail[500..].iter().all(|&s| s == 0.0));

    let after = sound(&fixtures().tone, 3.0, 0.1, 48_000, 2).unwrap();
    assert_eq!(after.frames(), 4_800);
    assert!(after.samples.iter().all(|&s| s == 0.0));
}

#[test]
fn sound_of_a_video() {
    let buf = sound(&fixtures().lossless, 1.0, 0.5, 48_000, 2).unwrap();
    let periods = rising_crossings(&left(&buf));
    assert!((218..=222).contains(&periods), "{periods} périodes");
}

#[test]
fn errors() {
    let f = fixtures();
    let invalid = |r: Result<AudioBuffer, MediaError>| matches!(r, Err(MediaError::Invalid { .. }));
    // Vidéo sans son, image.
    assert!(invalid(sound(&f.h264, 0.0, 0.1, 48_000, 2)));
    assert!(invalid(sound(&f.still, 0.0, 0.1, 48_000, 2)));
    assert!(invalid(sound(&f.tone, -1.0, 0.1, 48_000, 2)));
    assert!(invalid(sound(&f.tone, 0.0, 0.0, 48_000, 2)));
    assert!(invalid(sound(&f.tone, 0.0, 0.1, 48_000, 0)));
}
