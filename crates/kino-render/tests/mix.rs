//! Mixage du son d'une séquence, mesuré : niveaux, panoramique, position
//! d'un clic, vitesse, imbrication, fondus. Sans carte graphique.

use kino_core::*;
use kino_render::{mix_sequence, MediaSounds, Mixed, SoundSource};
use std::collections::HashMap;

const RATE: u32 = 48_000;

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Échantillon de la source (numéro) → (gauche, droite).
type Wave = Box<dyn Fn(i64) -> (f32, f32)>;

#[derive(Default)]
struct Fake {
    waves: HashMap<String, Wave>,
}

impl Fake {
    fn with(mut self, path: &str, wave: impl Fn(i64) -> (f32, f32) + 'static) -> Fake {
        self.waves.insert(path.into(), Box::new(wave));
        self
    }
}

impl SoundSource for Fake {
    fn sound(&mut self, media: &Media, first: i64, frames: usize, rate: u32) -> Result<Vec<f32>, String> {
        assert_eq!(rate, RATE);
        let wave = self.waves.get(&media.path).ok_or_else(|| format!("{} illisible", media.path))?;
        let mut out = Vec::with_capacity(frames * 2);
        for n in first..first + frames as i64 {
            let (l, r) = if n < 0 { (0.0, 0.0) } else { wave(n) };
            out.extend([l, r]);
        }
        Ok(out)
    }
}

/// Un son constant (même valeur à gauche et à droite).
fn dc(level: f32) -> impl Fn(i64) -> (f32, f32) {
    move |_| (level, level)
}

/// Silence, sauf 1 à l'échantillon `at`.
fn click(at: i64) -> impl Fn(i64) -> (f32, f32) {
    move |n| if n == at { (1.0, 1.0) } else { (0.0, 0.0) }
}

fn editor() -> Editor {
    Editor::new(Project::new("son"))
}

fn audio_track(ed: &mut Editor, sequence_id: Option<Id>) -> Id {
    ed.apply(Command::AddTrack { sequence_id, kind: TrackKind::Audio, name: None }).unwrap()[0]
}

fn import(ed: &mut Editor, path: &str, duration: f64) -> Id {
    ed.apply(Command::ImportMedia {
        path: path.into(),
        kind: MediaKind::Audio,
        duration: Some(secs(duration)),
        width: None,
        height: None,
        fps: None,
        has_audio: Some(true),
    })
    .unwrap()[0]
}

fn add(ed: &mut Editor, track_id: Id, source: Source, start: f64, source_in: f64, duration: f64) -> Id {
    let (media_id, source_sequence_id) = match source {
        Source::Media(id) => (Some(id), None),
        Source::Sequence(id) => (None, Some(id)),
        Source::Generator(_) => unreachable!(),
    };
    ed.apply(Command::AddClip {
        track_id,
        media_id,
        source_sequence_id,
        generator: None,
        start: secs(start),
        source_in: Some(secs(source_in)),
        duration: Some(secs(duration)),
        audio_track_id: None,
    })
    .unwrap()[0]
}

fn set(ed: &mut Editor, clip_id: Id, name: &str, value: f64) {
    ed.apply(Command::SetClipProp { clip_id, name: name.into(), value: Value::Number(value) }).unwrap();
}

fn speed(ed: &mut Editor, clip_id: Id, ratio: f64) {
    ed.apply(Command::SetClipSpeed { clip_id, speed: Speed::from_ratio(ratio), keep_duration: true }).unwrap();
}

fn mix(ed: &Editor, sounds: &mut dyn SoundSource, from: f64, until: f64) -> Mixed {
    let first = (from * RATE as f64) as i64;
    let frames = ((until - from) * RATE as f64) as usize;
    mix_sequence(ed.project(), ed.project().main().id, first, frames, RATE, sounds).unwrap()
}

/// (gauche, droite) de l'instant n.
fn at(mixed: &Mixed, n: usize) -> (f32, f32) {
    (mixed.samples[2 * n], mixed.samples[2 * n + 1])
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// Les instants non silencieux.
fn heard(mixed: &Mixed) -> Vec<usize> {
    (0..mixed.samples.len() / 2).filter(|&n| at(mixed, n) != (0.0, 0.0)).collect()
}

#[test]
fn a_clip_sounds_only_where_it_is_and_at_its_volume() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "dc.wav", 10.0);
    let clip = add(&mut ed, a, Source::Media(media), 1.0, 0.0, 2.0);
    let mut fake = Fake::default().with("dc.wav", dc(0.5));
    let m = mix(&ed, &mut fake, 0.0, 4.0);
    assert_eq!(m.samples.len(), 4 * RATE as usize * 2);
    assert!(m.warnings.is_empty());
    // De 1 s à 3 s, pile : 48 000 à 143 999.
    let h = heard(&m);
    assert_eq!((h[0], *h.last().unwrap(), h.len()), (48_000, 143_999, 96_000));
    assert_eq!(at(&m, 50_000), (0.5, 0.5));

    // -6,02 dB : moitié.
    set(&mut ed, clip, "volume", -6.0206);
    let m = mix(&ed, &mut fake, 1.0, 1.1);
    assert!(near(at(&m, 10).0, 0.25) && near(at(&m, 10).1, 0.25), "{:?}", at(&m, 10));

    // Deux clips sur deux pistes s'additionnent ; une piste muette se tait.
    let b = audio_track(&mut ed, None);
    add(&mut ed, b, Source::Media(media), 0.0, 0.0, 2.0);
    let m = mix(&ed, &mut fake, 1.0, 1.1);
    assert!(near(at(&m, 10).0, 0.75));
    ed.apply(Command::SetTrackFlags { track_id: b, muted: Some(true), locked: None }).unwrap();
    let m = mix(&ed, &mut fake, 1.0, 1.1);
    assert!(near(at(&m, 10).0, 0.25));
}

#[test]
fn pan_is_a_balance() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "dc.wav", 10.0);
    let clip = add(&mut ed, a, Source::Media(media), 0.0, 0.0, 1.0);
    let mut fake = Fake::default().with("dc.wav", dc(0.5));
    set(&mut ed, clip, "pan", 1.0);
    assert_eq!(at(&mix(&ed, &mut fake, 0.0, 0.01), 5), (0.0, 0.5));
    set(&mut ed, clip, "pan", -0.5);
    assert_eq!(at(&mix(&ed, &mut fake, 0.0, 0.01), 5), (0.5, 0.25));
}

#[test]
fn a_click_lands_on_the_right_sample() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "clic.wav", 10.0);
    // Clic à 0,5 s de la source ; le clip la prend à 0,2 s (6 images) et commence à 1 s : clic à 1,3 s.
    add(&mut ed, a, Source::Media(media), 1.0, 0.2, 2.0);
    let mut fake = Fake::default().with("clic.wav", click(24_000));
    let m = mix(&ed, &mut fake, 0.0, 4.0);
    assert_eq!(heard(&m), vec![62_400]);
    assert_eq!(at(&m, 62_400), (1.0, 1.0));
    // Mixé par petits morceaux décalés (comme la lecture) : au même endroit.
    let mut found = Vec::new();
    for k in 0..400 {
        let piece = mix_sequence(ed.project(), ed.project().main().id, k * 480 + 7, 480, RATE, &mut fake).unwrap();
        found.extend(heard(&piece).into_iter().map(|n| k * 480 + 7 + n as i64));
    }
    assert_eq!(found, vec![62_400]);
}

#[test]
fn speed_and_reverse_move_the_click() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "clic.wav", 10.0);
    let clip = add(&mut ed, a, Source::Media(media), 0.0, 0.0, 2.0);
    let mut fake = Fake::default().with("clic.wav", click(48_001));

    // Deux fois plus vite : le clic de 1 s (et un échantillon) arrive deux fois plus tôt.
    speed(&mut ed, clip, 2.0);
    let m = mix(&ed, &mut fake, 0.0, 3.0);
    assert_eq!(heard(&m), Vec::<usize>::new(), "48 001 est impair : jamais lu pile à vitesse 2");
    fake = Fake::default().with("clic.wav", click(48_000));
    let m = mix(&ed, &mut fake, 0.0, 3.0);
    assert_eq!(heard(&m), vec![24_000]);

    // Au ralenti de moitié (la plage de source n'est plus que [0, 1 s)) : le clic de
    // 0,5 s tombe sur 48 000, ses voisins l'entendent à moitié.
    speed(&mut ed, clip, 0.5);
    fake = Fake::default().with("clic.wav", click(24_000));
    let m = mix(&ed, &mut fake, 0.0, 3.0);
    assert_eq!(heard(&m), vec![47_999, 48_000, 48_001]);
    assert_eq!((at(&m, 47_999).0, at(&m, 48_000).0, at(&m, 48_001).0), (0.5, 1.0, 0.5));

    // À l'envers, vitesse 1 (la durée de 2 s est gardée : plage de source [0, 96 000)) :
    // l'échantillon k sort en 95 999 − k.
    speed(&mut ed, clip, -1.0);
    fake = Fake::default().with("clic.wav", click(1_000));
    let m = mix(&ed, &mut fake, 0.0, 3.0);
    assert_eq!(heard(&m), vec![94_999]);
}

#[test]
fn volume_keyframes_fade_the_sound() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "dc.wav", 10.0);
    let clip = add(&mut ed, a, Source::Media(media), 1.0, 0.0, 2.0);
    for (t, db) in [(0.0, 0.0), (1.0, -96.0)] {
        ed.apply(Command::SetClipKeyframe {
            clip_id: clip,
            prop: "volume".into(),
            time: secs(t),
            value: Value::Number(db),
            interp: Interp::Linear,
        })
        .unwrap();
    }
    let mut fake = Fake::default().with("dc.wav", dc(1.0));
    let m = mix(&ed, &mut fake, 1.0, 3.0);
    let level = |n: usize| at(&m, n).0;
    assert!(near(level(0), 1.0));
    // À mi-chemin : -48 dB.
    assert!(near(level(24_000), 10f32.powf(-48.0 / 20.0)), "{}", level(24_000));
    assert!((1..48_000).all(|n| level(n) < level(n - 1)), "le niveau doit baisser à chaque échantillon");
    assert!(level(60_000) < 2e-5, "après la dernière clé : -96 dB");
}

#[test]
fn a_transition_crossfades_at_constant_power() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let left_media = import(&mut ed, "gauche.wav", 10.0);
    let right_media = import(&mut ed, "droite.wav", 10.0);
    let left = add(&mut ed, a, Source::Media(left_media), 0.0, 0.0, 2.0);
    add(&mut ed, a, Source::Media(right_media), 2.0, 1.0, 2.0);
    ed.apply(Command::AddTransition {
        clip_id: left,
        kind: "cross_dissolve".into(),
        duration: secs(1.0),
        align: CutAlign::Center,
        params: Default::default(),
    })
    .unwrap();
    // L'un ne sonne qu'à gauche, l'autre qu'à droite : on lit chaque gain séparément.
    let mut fake = Fake::default().with("gauche.wav", |_| (1.0, 0.0)).with("droite.wav", |_| (0.0, 1.0));
    let m = mix(&ed, &mut fake, 0.0, 4.0);
    let s = |t: f64| at(&m, (t * RATE as f64) as usize);
    assert_eq!(s(1.0), (1.0, 0.0));
    assert!(near(s(2.0).0, std::f32::consts::FRAC_1_SQRT_2) && near(s(2.0).1, std::f32::consts::FRAC_1_SQRT_2));
    assert_eq!(s(3.0), (0.0, 1.0));
    for n in 72_000..120_000 {
        let (l, r) = at(&m, n);
        assert!((l * l + r * r - 1.0).abs() < 1e-3, "puissance {} à l'instant {n}", l * l + r * r);
    }
}

#[test]
fn a_nested_sequence_is_mixed_in_turn() {
    let mut ed = editor();
    let inner = ed
        .apply(Command::AddSequence { name: None, width: None, height: None, fps: None, sample_rate: None })
        .unwrap()[0];
    let inner_track = audio_track(&mut ed, Some(inner));
    let media = import(&mut ed, "clic.wav", 10.0);
    // Dans la séquence imbriquée : le clic (0,5 s de la source) à 1,5 s.
    add(&mut ed, inner_track, Source::Media(media), 1.0, 0.0, 2.0);
    let outer = audio_track(&mut ed, None);
    // Elle est prise à partir de 1 s et posée à 2 s : clic à 2,5 s, à -6 dB.
    let clip = add(&mut ed, outer, Source::Sequence(inner), 2.0, 1.0, 1.0);
    set(&mut ed, clip, "volume", -6.0206);
    let mut fake = Fake::default().with("clic.wav", click(24_000));
    let m = mix(&ed, &mut fake, 0.0, 4.0);
    assert_eq!(heard(&m), vec![120_000]);
    assert!(near(at(&m, 120_000).0, 0.5));
}

#[test]
fn an_unreadable_sound_is_silent_and_reported() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "perdu.wav", 10.0);
    let clip = add(&mut ed, a, Source::Media(media), 0.0, 0.0, 1.0);
    let m = mix(&ed, &mut Fake::default(), 0.0, 1.0);
    assert!(m.samples.iter().all(|&s| s == 0.0));
    assert_eq!(m.warnings, vec![format!("clip {clip} : perdu.wav illisible")]);
    // Fréquence absurde ou séquence inconnue : refusé.
    assert!(mix_sequence(ed.project(), ed.project().main().id, 0, 10, 0, &mut Fake::default()).is_err());
    assert!(mix_sequence(ed.project(), 999_999, 0, 10, RATE, &mut Fake::default()).is_err());
}

/// Un WAV mono 16 bits à 48 kHz, échantillon n = `wave(n)`.
fn write_wav(path: &std::path::Path, frames: usize, wave: impl Fn(usize) -> i16) {
    let data: Vec<u8> = (0..frames).flat_map(|n| wave(n).to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).unwrap();
}

#[test]
fn sounds_from_a_real_file_match_its_samples() {
    let dir = std::env::temp_dir().join(format!("kino-mix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rampe.wav");
    // Une valeur différente pour chaque échantillon : un décalage d'un seul se verrait.
    let wave = |n: usize| (((n * 7) % 60_000) as i32 - 30_000) as i16;
    write_wav(&path, 5 * RATE as usize, wave);
    let expected = |n: i64| wave(n as usize) as f32 / 32_768.0;

    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, path.to_str().unwrap(), 5.0);
    // Source de 1 s à 4 s posée à 0,5 s : elle traverse deux limites de morceaux (2 s et 4 s).
    let clip = add(&mut ed, a, Source::Media(media), 0.5, 1.0, 3.0);
    let mut sounds = MediaSounds::new(64 << 20);
    let m = mix(&ed, &mut sounds, 0.0, 4.0);
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
    for n in 24_000..168_000usize {
        let want = expected(n as i64 - 24_000 + 48_000);
        assert!(near(at(&m, n).0, want) && near(at(&m, n).1, want), "instant {n} : {:?} au lieu de {want}", at(&m, n));
    }

    // À l'envers : les mêmes échantillons dans l'autre sens, morceaux relus en reculant.
    speed(&mut ed, clip, -1.0);
    let m = mix(&ed, &mut sounds, 0.5, 3.5);
    for i in 0..144_000i64 {
        let want = expected(48_000 + 143_999 - i);
        assert!(near(at(&m, i as usize).0, want), "à l'envers, instant {i}");
    }
    // Petit budget : un morceau à la fois, toujours juste.
    let mut small = MediaSounds::new(1);
    let m = mix(&ed, &mut small, 0.5, 3.5);
    assert!(near(at(&m, 100_000).0, expected(48_000 + 43_999)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_speed_ramp_reads_the_source_where_the_core_says() {
    let mut ed = editor();
    let a = audio_track(&mut ed, None);
    let media = import(&mut ed, "rampe.wav", 10.0);
    let clip = add(&mut ed, a, Source::Media(media), 0.0, 0.0, 2.0);
    // 1 → 2 sur la première seconde, puis 2 : 3 s de source en 2 s.
    let keys = vec![
        Keyframe { time: secs(0.0), value: Value::Number(1.0), interp: Interp::Smooth },
        Keyframe { time: secs(1.0), value: Value::Number(2.0), interp: Interp::Linear },
    ];
    ed.apply(Command::SetClipAnimation { clip_id: clip, prop: "speed_ramp".into(), keys }).unwrap();
    // La source dit où on la lit : l'échantillon n vaut n / 10⁶.
    let mut fake = Fake::default().with("rampe.wav", |n| (n as f32 / 1e6, n as f32 / 1e6));
    let m = mix(&ed, &mut fake, 0.0, 2.0);
    let c = ed.project().clip(clip).unwrap().clone();
    for n in [0usize, 1_000, 24_000, 47_999, 48_000, 70_123, 95_000] {
        let want = c.source_time(secs(n as f64 / RATE as f64)).as_secs() * RATE as f64 / 1e6;
        let got = at(&m, n).0 as f64;
        assert!((got - want).abs() < 2e-6, "échantillon {n} : source {} au lieu de {}", got * 1e6, want * 1e6);
    }
    // Arrêtée (rampe à 0) : la même position tout du long.
    set(&mut ed, clip, "speed_ramp", 0.0);
    let m = mix(&ed, &mut fake, 0.0, 2.0);
    assert!(near(at(&m, 10).0, at(&m, 90_000).0));
}
