//! Mixage du son d'une séquence sur une plage d'échantillons, sans carte
//! graphique ni périphérique : le même code sert à la lecture et à l'export,
//! donc ce qu'on entend est ce qu'on exporte.
//!
//! Sortie en stéréo entrelacé (gauche, droite…). L'échantillon n est à
//! l'instant n / fréquence ; 705 600 000 ticks par seconde se divisent
//! exactement par 48 000 et 44 100, donc ces instants sont exacts.
//!
//! - Pistes audio non muettes seulement (une piste vidéo ne sonne pas : le son
//!   d'une prise est le clip lié de la piste audio).
//! - `volume` en décibels, `pan` en loi de balance (rien ne change au centre ;
//!   à droite toute, la gauche se tait et la droite reste entière). Animés :
//!   recalculés à chaque échantillon.
//! - Vitesse et sens inverse : position dans la source calculée exactement en
//!   entiers, interpolation linéaire entre deux échantillons.
//! - Effets audio du clip (`audio_fx`) : appliqués au son du clip, dans l'ordre,
//!   avant le volume et le panoramique, par morceaux d'une seconde calés sur le
//!   début du clip (avec le contexte que demandent les filtres) : le résultat
//!   ne dépend pas de la taille des blocs demandés, la lecture et l'export
//!   entendent la même chose.
//! - Transition sur une piste audio : fondu enchaîné à puissance constante.
//! - Séquence imbriquée : son propre mixage, à son tour.

use crate::audio_fx::{self, EffectsCache, Span};
use crate::gpu::RenderError;
use kino_core::{Clip, Id, Media, Param, Project, Sequence, Source, Time, Track, TrackKind, Value, TICKS_PER_SECOND};
use kino_media::{AudioStream, MediaInfo};
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

/// Canaux de la sortie du mixage.
pub const MIX_CHANNELS: usize = 2;
/// Comme pour l'image : garde-fou contre un fichier abîmé.
const MAX_DEPTH: usize = 16;
const TICKS: i128 = TICKS_PER_SECOND as i128;
/// Vitesse : millionièmes (voir `kino_core::Speed`).
const SPEED_UNIT: i128 = 1_000_000;

/// D'où vient le son des médias. En usage normal [`MediaSounds`], dans les
/// tests des sons fabriqués.
pub trait SoundSource {
    /// Le son du média en stéréo entrelacé : `frames` instants à partir de
    /// l'échantillon `first` de la source, à `rate` Hz. Avant le début ou
    /// après la fin du fichier : du silence. Toujours `frames × 2` valeurs.
    fn sound(&mut self, media: &Media, first: i64, frames: usize, rate: u32) -> Result<Vec<f32>, String>;

    /// Où garder le son traité par les effets audio d'un clip, s'il y a de quoi :
    /// sans mémoire, chaque appel le retraite (même résultat, plus lent).
    fn effects_cache(&mut self) -> Option<&mut EffectsCache> {
        None
    }
}

/// Un morceau mixé, et ce qui n'a pas pu y figurer.
pub struct Mixed {
    /// Stéréo entrelacé.
    pub samples: Vec<f32>,
    /// Clips muets faute de son lisible (fichier manquant…), sans doublon.
    pub warnings: Vec<String>,
}

/// L'instant de l'échantillon `n` à `rate` Hz (arrondi vers le bas si la
/// division n'est pas exacte).
pub fn sample_time(n: i64, rate: u32) -> Time {
    Time((n as i128 * TICKS).div_euclid(rate as i128) as i64)
}

/// Le premier échantillon à `rate` Hz qui tombe à l'instant `t` ou après.
pub fn sample_at(t: Time, rate: u32) -> i64 {
    let num = t.0 as i128 * rate as i128;
    (num.div_euclid(TICKS) + i128::from(num.rem_euclid(TICKS) != 0)) as i64
}

/// Mixe `frames` instants de la séquence `sequence_id` à partir de
/// l'échantillon `first` (position sur sa timeline), à `rate` Hz.
pub fn mix_sequence(
    project: &Project,
    sequence_id: Id,
    first: i64,
    frames: usize,
    rate: u32,
    sounds: &mut dyn SoundSource,
) -> Result<Mixed, RenderError> {
    let seq =
        project.sequence(sequence_id).ok_or_else(|| RenderError(format!("séquence {sequence_id} introuvable")))?;
    if !(8_000..=384_000).contains(&rate) {
        return Err(RenderError(format!("fréquence {rate} Hz impossible (de 8 000 à 384 000)")));
    }
    let mut mix = Mix { project, rate, sounds, warnings: Vec::new(), depth: 0 };
    let samples = mix.sequence(seq, first, frames);
    Ok(Mixed { samples, warnings: mix.warnings })
}

struct Mix<'a> {
    project: &'a Project,
    rate: u32,
    sounds: &'a mut dyn SoundSource,
    warnings: Vec<String>,
    depth: usize,
}

/// Plage où un clip sonne, poignées des transitions comprises, et ses fondus.
struct Reach {
    start: Time,
    end: Time,
    /// (début, durée) : le son monte (`fade_in`) ou descend (`fade_out`).
    fade_in: Option<(Time, Time)>,
    fade_out: Option<(Time, Time)>,
}

fn reach(track: &Track, clip: &Clip) -> Reach {
    let mut r = Reach { start: clip.start, end: clip.end(), fade_in: None, fade_out: None };
    let by_id = |id: Id| track.clips.iter().find(|c| c.id == id);
    for tr in &track.transitions {
        if tr.left == clip.id && by_id(tr.right).is_some() {
            let from = clip.end() - tr.before();
            r.end = from + tr.duration;
            r.fade_out = Some((from, tr.duration));
        }
        if tr.right == clip.id {
            if let Some(left) = by_id(tr.left) {
                let from = left.end() - tr.before();
                r.start = from;
                r.fade_in = Some((from, tr.duration));
            }
        }
    }
    r
}

/// Part du fondu écoulée à l'instant `t` (de 0 à 1).
fn progress(t: Time, (from, duration): (Time, Time)) -> f64 {
    ((t - from).0 as f64 / duration.0.max(1) as f64).clamp(0.0, 1.0)
}

fn number(value: Option<Value>, default: f64) -> f64 {
    match value {
        Some(Value::Number(n)) if n.is_finite() => n,
        _ => default,
    }
}

/// Avec une rampe de vitesse, échantillons entre deux positions calculées exactement.
const RAMP_STRIDE: usize = 256;

/// Gains gauche et droite d'un clip à l'instant `local` (depuis son début).
fn clip_gains(clip: &Clip, local: Time) -> (f32, f32) {
    let gain = 10f64.powf(number(clip.prop("volume", local), 0.0) / 20.0);
    let pan = number(clip.prop("pan", local), 0.0).clamp(-1.0, 1.0);
    ((gain * (1.0 - pan).min(1.0)) as f32, (gain * (1.0 + pan).min(1.0)) as f32)
}

impl Mix<'_> {
    fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn sequence(&mut self, seq: &Sequence, first: i64, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * MIX_CHANNELS];
        let end = first + frames as i64;
        for track in seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.muted) {
            for clip in &track.clips {
                let reach = reach(track, clip);
                let a = sample_at(reach.start, self.rate).max(first);
                let b = sample_at(reach.end, self.rate).min(end);
                if a < b {
                    self.clip(clip, &reach, a, b, &mut out[(a - first) as usize * MIX_CHANNELS..]);
                }
            }
        }
        out
    }

    /// Position dans la source (échantillon, fraction) de l'échantillon `m`
    /// de la timeline. Calcul exact : numérateur sur `TICKS × SPEED_UNIT`.
    fn source_position(&self, clip: &Clip, m: i64) -> (i64, f64) {
        let rate = self.rate as i128;
        let speed = clip.speed.0.unsigned_abs() as i128;
        // (instant de m − début du clip) × rate, en ticks.
        let local = m as i128 * TICKS - clip.start.0 as i128 * rate;
        let den = TICKS * SPEED_UNIT;
        let num = if clip.speed.is_reversed() {
            // Lu depuis la fin (exclue) de la plage : l'échantillon qui la précède.
            (clip.source_in + clip.span()).0 as i128 * rate * SPEED_UNIT - speed * local - den
        } else {
            clip.source_in.0 as i128 * rate * SPEED_UNIT + speed * local
        };
        (num.div_euclid(den) as i64, num.rem_euclid(den) as f64 / den as f64)
    }

    /// Avec une rampe de vitesse : la position dans la source (en
    /// échantillons, fraction comprise) de l'échantillon `m` de la timeline.
    fn ramp_position(&self, clip: &Clip, m: i64) -> f64 {
        let local = Time((m as i128 * TICKS / self.rate as i128) as i64) - clip.start;
        let at = clip.source_time(local).0 as f64 * self.rate as f64 / TICKS as f64;
        // À l'envers : l'échantillon qui précède la fin (exclue), comme sans rampe.
        if clip.speed.is_reversed() {
            at - 1.0
        } else {
            at
        }
    }

    /// Ajoute à `out` les échantillons `a..b` (timeline) du clip.
    fn clip(&mut self, clip: &Clip, reach: &Reach, a: i64, b: i64, out: &mut [f32]) {
        let signal = if clip.effects.is_empty() { self.dry(clip, a, b) } else { self.processed(clip, reach, a, b) };
        let Some(signal) = signal else { return };
        let animated = ["volume", "pan"].iter().any(|n| matches!(clip.props.get(*n), Some(Param::Animated(_))));
        let mut gains = clip_gains(clip, Time::ZERO);
        for (i, m) in (a..b).enumerate() {
            let t = sample_time(m, self.rate);
            if animated {
                gains = clip_gains(clip, t - clip.start);
            }
            let mut fade = 1.0;
            if let Some(f) = reach.fade_in {
                fade *= (progress(t, f) * FRAC_PI_2).sin();
            }
            if let Some(f) = reach.fade_out {
                fade *= (progress(t, f) * FRAC_PI_2).cos();
            }
            let (left, right) = (gains.0 * fade as f32, gains.1 * fade as f32);
            out[i * MIX_CHANNELS] += signal[i * MIX_CHANNELS] * left;
            out[i * MIX_CHANNELS + 1] += signal[i * MIX_CHANNELS + 1] * right;
        }
    }

    /// Le son du clip aux échantillons `a..b` de la timeline, vitesse comprise,
    /// avant effets, volume et fondus.
    fn dry(&mut self, clip: &Clip, a: i64, b: i64) -> Option<Vec<f32>> {
        // Avec une rampe, la position exacte tous les `RAMP_STRIDE` échantillons,
        // droite entre deux (l'intégrale de la rampe coûte trop pour chacun).
        let ramp = clip.has_ramp();
        let anchors: Vec<f64> = if ramp {
            (0..=((b - a) as usize).div_ceil(RAMP_STRIDE))
                .map(|k| self.ramp_position(clip, a + (k * RAMP_STRIDE) as i64))
                .collect()
        } else {
            Vec::new()
        };
        let position = |this: &Self, m: i64| -> (i64, f64) {
            if !ramp {
                return this.source_position(clip, m);
            }
            let i = (m - a) as usize;
            let (k, r) = (i / RAMP_STRIDE, (i % RAMP_STRIDE) as f64 / RAMP_STRIDE as f64);
            let at = anchors[k] + (anchors[k + 1] - anchors[k]) * r;
            (at.floor() as i64, at - at.floor())
        };
        let (p0, _) = position(self, a);
        let (p1, _) = position(self, b - 1);
        let lo = p0.min(p1);
        let len = (p0.max(p1) - lo + 2) as usize;
        let source = self.read(clip, lo, len)?;
        let mut out = Vec::with_capacity((b - a) as usize * MIX_CHANNELS);
        for m in a..b {
            let (p, frac) = position(self, m);
            let j = (p - lo) as usize * MIX_CHANNELS;
            let frac = frac as f32;
            for c in 0..MIX_CHANNELS {
                out.push(source[j + c] * (1.0 - frac) + source[j + MIX_CHANNELS + c] * frac);
            }
        }
        Some(out)
    }

    /// Le son du clip traité par ses effets audio, échantillons `a..b`.
    fn processed(&mut self, clip: &Clip, reach: &Reach, a: i64, b: i64) -> Option<Vec<f32>> {
        let (rs, re) = (sample_at(reach.start, self.rate), sample_at(reach.end, self.rate));
        let len = self.rate as i64;
        let key = self.effects_key(clip, reach);
        let mut out = vec![0.0f32; (b - a) as usize * MIX_CHANNELS];
        for k in (a - rs).div_euclid(len)..=(b - 1 - rs).div_euclid(len) {
            let c0 = rs + k * len;
            let chunk = match self.sounds.effects_cache().and_then(|cache| cache.get((key, k))) {
                Some(chunk) => chunk,
                None => {
                    let chunk = Arc::new(self.effects_chunk(clip, rs, re, c0, (c0 + len).min(re))?);
                    if let Some(cache) = self.sounds.effects_cache() {
                        cache.insert((key, k), Arc::clone(&chunk));
                    }
                    chunk
                }
            };
            let (from, to) = (a.max(c0), b.min(c0 + len));
            let src = &chunk[(from - c0) as usize * MIX_CHANNELS..(to - c0) as usize * MIX_CHANNELS];
            out[(from - a) as usize * MIX_CHANNELS..(to - a) as usize * MIX_CHANNELS].copy_from_slice(src);
        }
        Some(out)
    }

    /// Le morceau `c0..c1` du clip traité, calculé avec le contexte que
    /// demandent ses effets (sans sortir de `rs..re`, où le clip sonne).
    fn effects_chunk(&mut self, clip: &Clip, rs: i64, re: i64, c0: i64, c1: i64) -> Option<Vec<f32>> {
        let (pre, post) = audio_fx::context(&clip.effects, self.rate);
        let (lo, hi) = ((c0 - pre as i64).max(rs), (c1 + post as i64).min(re));
        let mut buf = self.dry(clip, lo, hi)?;
        let span = Span {
            rate: self.rate,
            first: lo,
            clip_start: sample_at(clip.start, self.rate),
            clip_end: sample_at(clip.end(), self.rate),
            clip_time: clip.start,
        };
        let id = clip.id;
        let mut problems = Vec::new();
        audio_fx::run(&clip.effects, &span, &mut buf, &mut |p| problems.push(format!("clip {id} : {p}")));
        for p in problems {
            self.warn(p);
        }
        Some(buf[(c0 - lo) as usize * MIX_CHANNELS..(c1 - lo) as usize * MIX_CHANNELS].to_vec())
    }

    /// Empreinte de ce dont dépend le son traité d'un clip : le clip lui-même
    /// (effets, vitesse, plage…), où il sonne, la fréquence, et la séquence
    /// qu'il lit s'il en lit une.
    fn effects_key(&self, clip: &Clip, reach: &Reach) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_vec(clip).unwrap_or_default().hash(&mut h);
        if let Source::Sequence(id) = clip.source {
            serde_json::to_vec(&self.project.sequence(id)).unwrap_or_default().hash(&mut h);
        }
        (reach.start, reach.end, self.rate).hash(&mut h);
        h.finish()
    }

    /// Le son de la source du clip, échantillons `first..first + frames`.
    /// `None` : rien à entendre (générateur, source illisible, signalée).
    fn read(&mut self, clip: &Clip, first: i64, frames: usize) -> Option<Vec<f32>> {
        let mut samples = match clip.source {
            Source::Media(id) => {
                let Some(media) = self.project.media(id) else {
                    self.warn(format!("clip {} : média {id} introuvable", clip.id));
                    return None;
                };
                match self.sounds.sound(media, first, frames, self.rate) {
                    Ok(samples) => samples,
                    Err(e) => {
                        self.warn(format!("clip {} : {e}", clip.id));
                        return None;
                    }
                }
            }
            Source::Sequence(id) => {
                let project = self.project;
                let Some(inner) = project.sequence(id) else {
                    self.warn(format!("clip {} : séquence {id} introuvable", clip.id));
                    return None;
                };
                if self.depth >= MAX_DEPTH {
                    self.warn(format!("clip {} : séquences imbriquées trop profondément", clip.id));
                    return None;
                }
                self.depth += 1;
                let samples = self.sequence(inner, first, frames);
                self.depth -= 1;
                samples
            }
            Source::Generator(_) => return None,
        };
        samples.resize(frames * MIX_CHANNELS, 0.0);
        Some(samples)
    }
}

/// Un morceau en mémoire : (chemin, fréquence, numéro).
type ChunkKey = (String, u32, i64);

/// Durée d'un morceau gardé en mémoire.
const CHUNK_SECS: i64 = 2;

/// Le son lu dans les fichiers par ffmpeg, par morceaux de deux secondes
/// gardés en mémoire (dans un budget). Un décodeur reste ouvert par fichier
/// tant que les morceaux demandés se suivent : en lecture normale, ffmpeg
/// n'est lancé qu'une fois ; à l'envers ou après un saut, il est relancé.
pub struct MediaSounds {
    infos: HashMap<String, Result<MediaInfo, String>>,
    /// (chemin, fréquence, numéro) → (échantillons, dernier usage).
    chunks: HashMap<ChunkKey, (Arc<Vec<f32>>, u64)>,
    /// (chemin, fréquence) → (décodeur, numéro du prochain morceau qu'il donnera).
    streams: HashMap<(String, u32), (AudioStream, i64)>,
    budget: usize,
    used: usize,
    clock: u64,
    effects: EffectsCache,
}

impl MediaSounds {
    /// `budget_bytes` : mémoire que les morceaux peuvent occuper (au moins un morceau est gardé).
    pub fn new(budget_bytes: usize) -> MediaSounds {
        MediaSounds {
            infos: HashMap::new(),
            chunks: HashMap::new(),
            streams: HashMap::new(),
            budget: budget_bytes,
            used: 0,
            clock: 0,
            effects: EffectsCache::new(budget_bytes / 4),
        }
    }

    fn chunk(&mut self, path: &str, info: &MediaInfo, rate: u32, k: i64) -> Result<Arc<Vec<f32>>, String> {
        self.clock += 1;
        let key = (path.to_owned(), rate, k);
        if let Some((samples, used)) = self.chunks.get_mut(&key) {
            *used = self.clock;
            return Ok(Arc::clone(samples));
        }
        let len = CHUNK_SECS as usize * rate as usize;
        let stream_key = (path.to_owned(), rate);
        if self.streams.get(&stream_key).is_none_or(|(_, next)| *next != k) {
            let start = sample_time(k * len as i64, rate);
            let stream = AudioStream::open(Path::new(path), info, start, rate, MIX_CHANNELS as u16)
                .map_err(|e| e.to_string())?;
            self.streams.insert(stream_key.clone(), (stream, k));
        }
        let (stream, next) = self.streams.get_mut(&stream_key).expect("ouvert juste avant");
        let buffer = match stream.read(len) {
            Ok(buffer) => buffer,
            Err(e) => {
                self.streams.remove(&stream_key);
                return Err(e.to_string());
            }
        };
        *next = k + 1;
        let samples = Arc::new(buffer.samples);
        self.used += samples.len() * 4;
        self.chunks.insert(key.clone(), (Arc::clone(&samples), self.clock));
        while self.used > self.budget && self.chunks.len() > 1 {
            let oldest = self.chunks.iter().filter(|(k, _)| **k != key).min_by_key(|(_, (_, used))| *used);
            let Some(oldest) = oldest.map(|(k, _)| k.clone()) else { break };
            if let Some((gone, _)) = self.chunks.remove(&oldest) {
                self.used -= gone.len() * 4;
            }
        }
        Ok(samples)
    }
}

impl SoundSource for MediaSounds {
    fn effects_cache(&mut self) -> Option<&mut EffectsCache> {
        Some(&mut self.effects)
    }

    fn sound(&mut self, media: &Media, first: i64, frames: usize, rate: u32) -> Result<Vec<f32>, String> {
        let info = self
            .infos
            .entry(media.path.clone())
            .or_insert_with(|| kino_media::probe(Path::new(&media.path)).map_err(|e| e.to_string()))
            .clone()?;
        let mut out = vec![0.0f32; frames * MIX_CHANNELS];
        if info.audio_channels.is_none() {
            return Ok(out);
        }
        let len = CHUNK_SECS * rate as i64;
        let last = info.duration.map(|d| sample_at(d, rate));
        let mut n = first;
        let end = first + frames as i64;
        while n < end {
            let k = n.div_euclid(len);
            let offset = n - k * len;
            let take = (len - offset).min(end - n);
            if k >= 0 && last.is_none_or(|last| k * len < last) {
                let chunk = self.chunk(&media.path, &info, rate, k)?;
                let from = offset as usize * MIX_CHANNELS;
                let to = (from + take as usize * MIX_CHANNELS).min(chunk.len());
                let at = (n - first) as usize * MIX_CHANNELS;
                if from < to {
                    out[at..at + to - from].copy_from_slice(&chunk[from..to]);
                }
            }
            n += take;
        }
        Ok(out)
    }
}
