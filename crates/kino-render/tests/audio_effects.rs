//! Effets audio, mesurés : gain, fondus, égaliseur, compresseur, réduction de
//! bruit ; et le même son quelle que soit la taille des blocs demandés.

use kino_core::*;
use kino_render::{mix_sequence, EffectsCache, Mixed, SoundSource};
use std::collections::BTreeMap;
use std::f64::consts::PI;

const RATE: u32 = 48_000;

type Wave = Box<dyn Fn(i64) -> (f32, f32)>;

struct Fake {
    wave: Wave,
    cache: Option<EffectsCache>,
}

impl Fake {
    fn new(wave: impl Fn(i64) -> (f32, f32) + 'static) -> Fake {
        Fake { wave: Box::new(wave), cache: None }
    }
    fn cached(mut self) -> Fake {
        self.cache = Some(EffectsCache::new(64 << 20));
        self
    }
}

impl SoundSource for Fake {
    fn sound(&mut self, _media: &Media, first: i64, frames: usize, _rate: u32) -> Result<Vec<f32>, String> {
        Ok((first..first + frames as i64)
            .flat_map(|n| {
                let (l, r) = if n < 0 { (0.0, 0.0) } else { (self.wave)(n) };
                [l, r]
            })
            .collect())
    }
    fn effects_cache(&mut self) -> Option<&mut EffectsCache> {
        self.cache.as_mut()
    }
}

fn dc(level: f32) -> impl Fn(i64) -> (f32, f32) {
    move |_| (level, level)
}

fn sine(freq: f64, amp: f64) -> impl Fn(i64) -> (f32, f32) {
    move |n| {
        let v = (amp * (2.0 * PI * freq * n as f64 / RATE as f64).sin()) as f32;
        (v, v)
    }
}

/// Bruit blanc pseudo-aléatoire, régulier d'un appel à l'autre.
fn noise(n: i64) -> f32 {
    let mut x = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x as f64 / u64::MAX as f64 * 2.0 - 1.0) as f32
}

/// Un clip audio de `seconds` à 0 s ; renvoie (éditeur, clip).
fn clip(seconds: f64) -> (Editor, Id) {
    let mut ed = Editor::new(Project::new("effets"));
    let media = ed
        .apply(Command::ImportMedia {
            path: "son.wav".into(),
            kind: MediaKind::Audio,
            duration: Some(Time::from_secs(seconds)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(Time::from_secs(seconds)),
            audio_track_id: None,
        })
        .unwrap()[0];
    (ed, clip)
}

fn effect(ed: &mut Editor, clip_id: Id, kind: &str, params: &[(&str, Value)]) -> Id {
    let params: BTreeMap<String, Value> = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    ed.apply(Command::AddEffect { clip_id, kind: kind.into(), params }).unwrap()[0]
}

fn n(v: f64) -> Value {
    Value::Number(v)
}

fn mix(ed: &Editor, sounds: &mut dyn SoundSource, from: f64, until: f64) -> Mixed {
    let first = (from * RATE as f64).round() as i64;
    let frames = ((until - from) * RATE as f64).round() as usize;
    mix_sequence(ed.project(), ed.project().main().id, first, frames, RATE, sounds).unwrap()
}

fn left(mixed: &Mixed) -> Vec<f32> {
    mixed.samples.chunks(2).map(|lr| lr[0]).collect()
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

fn peak(samples: &[f32]) -> f64 {
    samples.iter().fold(0f64, |m, &s| m.max((s as f64).abs()))
}

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn gain_multiplies_and_follows_its_keyframes() {
    let (mut ed, c) = clip(2.0);
    let gain = effect(&mut ed, c, "gain", &[("gain", n(20.0 * 2f64.log10()))]);
    let out = left(&mix(&ed, &mut Fake::new(dc(0.25)), 0.0, 1.0));
    assert!(out.iter().all(|&s| near(s as f64, 0.5, 1e-5)), "{}", out[0]);
    // De 0 dB à -20 dB entre 0 et 1 s : à 0,5 s, -10 dB.
    for (t, db) in [(0.0, 0.0), (1.0, -20.0)] {
        ed.apply(Command::SetKeyframe {
            effect_id: gain,
            param: "gain".into(),
            time: Time::from_secs(t),
            value: n(db),
            interp: Interp::Linear,
        })
        .unwrap();
    }
    let out = left(&mix(&ed, &mut Fake::new(dc(1.0)), 0.0, 1.5));
    assert!(near(out[0] as f64, 1.0, 1e-5));
    assert!(near(out[24_000] as f64, 10f64.powf(-0.5), 2e-3), "{}", out[24_000]);
    assert!(near(out[60_000] as f64, 0.1, 1e-5), "{}", out[60_000]);
}

#[test]
fn fades_start_and_end_on_the_edges_of_the_clip() {
    let (mut ed, c) = clip(4.0);
    effect(&mut ed, c, "fade", &[("fade_in", n(1.0)), ("fade_out", n(2.0)), ("curve", Value::Text("linear".into()))]);
    let out = left(&mix(&ed, &mut Fake::new(dc(0.5)), 0.0, 4.0));
    assert_eq!(out[0], 0.0, "silence au premier instant");
    assert!(near(out[24_000] as f64, 0.25, 1e-4), "{}", out[24_000]);
    assert!(near(out[48_000] as f64, 0.5, 1e-4) && near(out[96_000] as f64, 0.5, 1e-4));
    assert!(near(out[144_000] as f64, 0.25, 1e-4), "{}", out[144_000]);
    assert_eq!(*out.last().unwrap(), 0.0, "silence au dernier instant");
    // Douce : la moitié au milieu de la montée, mais plus lente au départ.
    let (mut ed, c) = clip(4.0);
    effect(&mut ed, c, "fade", &[("fade_in", n(1.0))]);
    let out = left(&mix(&ed, &mut Fake::new(dc(0.5)), 0.0, 1.0));
    assert!(near(out[24_000] as f64, 0.25, 1e-4) && out[4_800] < 0.5 * 0.1, "{} {}", out[24_000], out[4_800]);
}

#[test]
fn the_equalizer_moves_each_band_by_its_gain() {
    // Mesuré sur la seconde du milieu, une fois le filtre établi.
    let level = |params: &[(&str, Value)], freq: f64| {
        let (mut ed, c) = clip(3.0);
        effect(&mut ed, c, "equalizer", params);
        rms(&left(&mix(&ed, &mut Fake::new(sine(freq, 0.5)), 1.0, 2.0))) / (0.5 / 2f64.sqrt())
    };
    let db = |ratio: f64| 20.0 * ratio.log10();
    // Graves à -12 dB sous 1 kHz : 60 Hz baisse de 12 dB, 15 kHz ne bouge pas.
    let lows = [("low_gain", n(-12.0)), ("low_freq", n(1000.0))];
    assert!(near(db(level(&lows, 60.0)), -12.0, 0.2), "{}", db(level(&lows, 60.0)));
    assert!(near(db(level(&lows, 15_000.0)), 0.0, 0.2), "{}", db(level(&lows, 15_000.0)));
    // Médiums +6 dB à 2 kHz : pile à 2 kHz, +6 ; loin, rien.
    let mids = [("mid_gain", n(6.0)), ("mid_freq", n(2000.0)), ("mid_q", n(2.0))];
    assert!(near(db(level(&mids, 2000.0)), 6.0, 0.1), "{}", db(level(&mids, 2000.0)));
    assert!(near(db(level(&mids, 100.0)), 0.0, 0.2), "{}", db(level(&mids, 100.0)));
    // Aigus +9 dB au-dessus de 3 kHz.
    let highs = [("high_gain", n(9.0)), ("high_freq", n(3000.0))];
    assert!(near(db(level(&highs, 16_000.0)), 9.0, 0.3), "{}", db(level(&highs, 16_000.0)));
    assert!(near(db(level(&highs, 80.0)), 0.0, 0.2), "{}", db(level(&highs, 80.0)));
    // Tout à 0 : le son passe tel quel.
    assert!(near(level(&[], 440.0), 1.0, 1e-4));
}

#[test]
fn the_compressor_reduces_above_the_threshold_only() {
    let params = [("threshold", n(-20.0)), ("ratio", n(4.0)), ("attack", n(5.0)), ("release", n(50.0))];
    // 0,5 = -6,02 dB : 13,98 dB au-dessus du seuil, réduits des trois quarts.
    let (mut ed, c) = clip(2.0);
    effect(&mut ed, c, "compressor", &params);
    let out = left(&mix(&ed, &mut Fake::new(dc(0.5)), 0.0, 2.0));
    let expected = 0.5 * 10f64.powf(-(20.0 * 0.5f64.log10() + 20.0) * 0.75 / 20.0);
    assert!(near(out[48_000] as f64, expected, 1e-4), "{} au lieu de {expected}", out[48_000]);
    // L'attaque : le premier instant passe presque entier, puis la réduction s'installe en quelques ms.
    assert!(out[0] > 0.45, "{}", out[0]);
    assert!(near(out[2_400] as f64, expected, 0.01), "{}", out[2_400]);
    // Sous le seuil (0,05 = -26 dB), rien ne change ; makeup s'ajoute à tout.
    let out = left(&mix(&ed, &mut Fake::new(dc(0.05)), 0.0, 1.0));
    assert!(out.iter().all(|&s| near(s as f64, 0.05, 1e-6)));
    let (mut ed, c) = clip(2.0);
    effect(&mut ed, c, "compressor", &[("threshold", n(-20.0)), ("makeup", n(6.0))]);
    let out = left(&mix(&ed, &mut Fake::new(dc(0.05)), 0.0, 1.0));
    assert!(near(out[24_000] as f64, 0.05 * 10f64.powf(6.0 / 20.0), 1e-5), "{}", out[24_000]);
}

#[test]
fn effects_come_before_the_volume() {
    // Le compresseur entend le son du clip, pas celui baissé par le volume : même réduction.
    let (mut ed, c) = clip(2.0);
    effect(&mut ed, c, "compressor", &[("threshold", n(-20.0)), ("ratio", n(4.0))]);
    ed.apply(Command::SetClipProp { clip_id: c, name: "volume".into(), value: n(-20.0) }).unwrap();
    let out = left(&mix(&ed, &mut Fake::new(dc(0.5)), 0.0, 2.0));
    let expected = 0.5 * 10f64.powf(-(20.0 * 0.5f64.log10() + 20.0) * 0.75 / 20.0) * 0.1;
    assert!(near(out[72_000] as f64, expected, 1e-5), "{} au lieu de {expected}", out[72_000]);
}

#[test]
fn denoise_removes_the_hiss_and_keeps_the_tone() {
    // Un la de 1 kHz pendant la première seconde, un souffle (-55 dB) tout le long.
    fn tone(n: i64) -> f32 {
        if n < 48_000 {
            sine(1000.0, 0.5)(n).0
        } else {
            0.0
        }
    }
    fn noisy(n: i64) -> (f32, f32) {
        let v = tone(n) + 0.003 * noise(n);
        (v, v)
    }
    let (mut ed, c) = clip(2.0);
    let fx = effect(&mut ed, c, "denoise", &[("threshold", n(-50.0)), ("reduction", n(30.0))]);
    let out = left(&mix(&ed, &mut Fake::new(noisy), 0.0, 2.0));
    // Le souffle seul : 30 dB de moins.
    let input: Vec<f32> = (0..96_000).map(|n| noisy(n).0).collect();
    let (hiss_in, hiss_out) = (rms(&input[60_000..90_000]), rms(&out[60_000..90_000]));
    let drop = 20.0 * (hiss_out / hiss_in).log10();
    assert!(near(drop, -30.0, 1.0), "le souffle baisse de {drop:.1} dB");
    // Le la garde son niveau.
    let clean: Vec<f32> = (6_000..42_000).map(tone).collect();
    let kept = rms(&out[6_000..42_000]) / rms(&clean);
    assert!(near(kept, 1.0, 0.01), "{kept}");
    // Sans réduction, le son ressort tel quel (fenêtres recollées sans trace).
    ed.apply(Command::SetParam { effect_id: fx, name: "reduction".into(), value: n(0.0) }).unwrap();
    let out = left(&mix(&ed, &mut Fake::new(noisy), 0.0, 2.0));
    let worst = out.iter().zip(&input).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-5, "écart {worst}");
}

#[test]
fn the_sound_does_not_depend_on_the_blocks_asked_for() {
    let (mut ed, c) = clip(3.0);
    effect(&mut ed, c, "equalizer", &[("low_gain", n(6.0)), ("high_gain", n(-6.0))]);
    effect(&mut ed, c, "compressor", &[("threshold", n(-12.0)), ("ratio", n(3.0)), ("release", n(300.0))]);
    effect(&mut ed, c, "denoise", &[]);
    effect(&mut ed, c, "fade", &[("fade_in", n(0.3)), ("fade_out", n(0.3))]);
    let wave = |n: i64| {
        let v = 0.6 * (2.0 * PI * 220.0 * n as f64 / RATE as f64).sin() as f32 * ((n / 7_000) % 3) as f32 / 2.0
            + 0.01 * noise(n);
        (v, -v)
    };
    let whole = mix(&ed, &mut Fake::new(wave), 0.0, 3.0).samples;
    // Par blocs de 1 024 instants comme la lecture, avec mémoire ; sans mémoire, des blocs de
    // 7 919 (chaque bloc retraite alors ses morceaux : des blocs plus courts seraient lents ici).
    for (block, mut sounds) in [(1024, Fake::new(wave).cached()), (7919, Fake::new(wave))] {
        let mut pieces = Vec::new();
        let mut first = 0;
        while first < 3 * RATE as i64 {
            let frames = block.min(3 * RATE as usize - first as usize);
            let m = mix_sequence(ed.project(), ed.project().main().id, first, frames, RATE, &mut sounds).unwrap();
            pieces.extend(m.samples);
            first += frames as i64;
        }
        assert_eq!(pieces.len(), whole.len());
        let worst = pieces.iter().zip(&whole).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert_eq!(worst, 0.0, "écart de {worst} entre les blocs et le tout");
    }
    assert!(peak(&whole) > 0.1, "il y a du son");
}

#[test]
fn an_unknown_audio_effect_is_skipped_and_reported() {
    let (mut ed, c) = clip(1.0);
    effect(&mut ed, c, "reverb", &[]);
    let mixed = mix(&ed, &mut Fake::new(dc(0.5)), 0.0, 1.0);
    assert!(left(&mixed).iter().all(|&s| near(s as f64, 0.5, 1e-6)));
    assert!(mixed.warnings.iter().any(|w| w.contains("reverb")), "{:?}", mixed.warnings);
}
