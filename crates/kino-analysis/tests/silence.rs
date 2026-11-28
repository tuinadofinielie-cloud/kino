//! Repérage des silences sur un son synthétique (étape 7.2).

use kino_analysis::silence::{silences, SilenceDetector, SilenceOptions};
use kino_core::{Time, TimeRange};

const RATE: u32 = 48_000;

/// Stéréo : des morceaux (durée, amplitude) d'un la à 440 Hz ; amplitude 0,001 = un souffle à −60 dB.
fn sound(parts: &[(f64, f32)]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut n = 0u64;
    for &(secs, amp) in parts {
        for _ in 0..(secs * RATE as f64).round() as u64 {
            let x = amp * (2.0 * std::f32::consts::PI * 440.0 * n as f32 / RATE as f32).sin();
            out.extend([x, x]);
            n += 1;
        }
    }
    out
}

fn secs(r: &[TimeRange]) -> Vec<(f64, f64)> {
    r.iter()
        .map(|r| ((r.start.as_secs() * 1000.0).round() / 1000.0, (r.end.as_secs() * 1000.0).round() / 1000.0))
        .collect()
}

#[test]
fn les_silences_assez_longs_avec_leurs_marges() {
    let s = sound(&[(0.8, 0.0), (1.0, 0.5), (1.0, 0.001), (0.2, 0.5), (0.3, 0.0), (1.0, 0.5), (2.0, 0.0)]);
    let found = silences(&s, RATE, 2, SilenceOptions::default());
    // Début : pas de marge avant ; 2,0–2,3 s gardé (trop court) ; fin : pas de marge après.
    assert_eq!(secs(&found), [(0.0, 0.7), (1.9, 2.7), (4.4, 6.3)]);
}

#[test]
fn par_morceaux_comme_d_un_coup() {
    let s = sound(&[(1.0, 0.5), (1.5, 0.0), (1.0, 0.3)]);
    let options = SilenceOptions { threshold_db: -30.0, min_duration: Time::from_secs(1.0), padding: Time::ZERO };
    let whole = silences(&s, RATE, 2, options);
    let mut d = SilenceDetector::new(RATE, 2, options);
    for chunk in s.chunks(12_345) {
        d.push(chunk);
    }
    assert_eq!(d.finish(), whole);
    assert_eq!(secs(&whole), [(1.0, 2.5)]);
}

#[test]
fn le_seuil_decide() {
    let s = sound(&[(1.0, 0.5), (1.0, 0.01), (1.0, 0.5)]);
    // 0,01 crête ≈ −43 dB efficace : silence à −40 dB, pas à −50 dB.
    assert_eq!(secs(&silences(&s, RATE, 2, SilenceOptions::default())), [(1.1, 1.9)]);
    let strict = SilenceOptions { threshold_db: -50.0, ..SilenceOptions::default() };
    assert!(silences(&s, RATE, 2, strict).is_empty());
    assert!(silences(&[], RATE, 2, SilenceOptions::default()).is_empty());
}
