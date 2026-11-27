//! Effets audio : gain, fondus, égaliseur, compresseur, réduction de bruit.
//!
//! Un effet audio est un fichier de ce dossier : sa déclaration (nom,
//! paramètres typés avec défauts et bornes, comme le manifeste d'un effet
//! vidéo) et son traitement, sur le processeur. Il est rangé dans le même
//! registre que les effets vidéo, avec le type [`EffectKind::Audio`] : les
//! agents le voient dans `list_effects`, l'inspecteur en tire ses réglages.
//! En ajouter un : un fichier, et une ligne dans [`ALL`].
//!
//! Sur un clip d'une piste audio, `Clip.effects` est sa chaîne d'effets audio,
//! appliquée dans l'ordre par le mixage, avant le volume, le panoramique et les
//! fondus enchaînés des transitions.
//!
//! [`EffectKind::Audio`]: crate::EffectKind::Audio

use crate::effects::{EffectParam, ParamKind};
use crate::mix::{sample_time, MIX_CHANNELS};
use kino_core::{Effect, Param, Time, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

mod compressor;
mod denoise;
mod equalizer;
mod fade;
mod gain;

/// Un effet audio : sa déclaration et son traitement.
pub(crate) trait AudioEffect: Sync {
    fn name(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn params(&self) -> Vec<EffectParam>;
    /// Instants dont l'effet a besoin avant et après ceux qu'il rend (mémoire
    /// d'un filtre, fenêtre d'analyse). Le mixage les lui donne.
    fn context(&self, _p: &Params, _rate: u32) -> (usize, usize) {
        (0, 0)
    }
    /// Traite `buf` (stéréo entrelacé) sur place ; `span` dit où il est.
    fn process(&self, p: &Params, span: &Span, buf: &mut [f32]);
}

/// Les effets audio intégrés.
const ALL: &[&dyn AudioEffect] =
    &[&gain::Gain, &fade::Fade, &equalizer::Equalizer, &compressor::Compressor, &denoise::Denoise];

struct Declared {
    effect: &'static dyn AudioEffect,
    params: Vec<EffectParam>,
}

fn declared() -> &'static [Declared] {
    static LIST: OnceLock<Vec<Declared>> = OnceLock::new();
    LIST.get_or_init(|| ALL.iter().map(|&effect| Declared { effect, params: effect.params() }).collect())
}

fn find(kind: &str) -> Option<&'static Declared> {
    declared().iter().find(|d| d.effect.name() == kind)
}

/// (nom, libellé, description, paramètres) de chaque effet audio, pour le registre.
pub(crate) fn specs() -> impl Iterator<Item = (&'static str, &'static str, &'static str, Vec<EffectParam>)> {
    declared().iter().map(|d| (d.effect.name(), d.effect.label(), d.effect.description(), d.params.clone()))
}

/// Les valeurs des paramètres d'un effet du projet, à un instant : celles
/// stockées si elles conviennent, sinon le défaut ; les nombres sont ramenés
/// dans leurs bornes.
pub(crate) struct Params<'a> {
    effect: &'a Effect,
    specs: &'a [EffectParam],
}

impl Params<'_> {
    fn spec(&self, name: &str) -> &EffectParam {
        self.specs.iter().find(|p| p.name == name).expect("paramètre déclaré par l'effet")
    }

    fn clamp(spec: &EffectParam, n: f64) -> f64 {
        n.max(spec.min.unwrap_or(f64::MIN)).min(spec.max.unwrap_or(f64::MAX))
    }

    /// Le nombre `name` à l'instant `t` (depuis le début du clip).
    pub fn number(&self, name: &str, t: Time) -> f64 {
        let spec = self.spec(name);
        let default = spec.default.as_number().unwrap_or(0.0);
        let value = self.effect.params.get(name).map(|p| p.sample(t));
        match value {
            Some(Value::Number(n)) if n.is_finite() => Self::clamp(spec, n),
            _ => default,
        }
    }

    /// Le plus grand que prend le nombre `name` sur tout le clip.
    pub fn max_number(&self, name: &str) -> f64 {
        match self.effect.params.get(name) {
            Some(Param::Animated(keys)) if !keys.is_empty() => keys
                .iter()
                .filter_map(|k| k.value.as_number())
                .fold(f64::MIN, f64::max)
                .max(self.number(name, Time::ZERO)),
            _ => self.number(name, Time::ZERO),
        }
    }

    /// Le choix `name` (fixe ; un choix ne s'anime pas).
    pub fn choice(&self, name: &str) -> String {
        let spec = self.spec(name);
        match self.effect.params.get(name).map(|p| p.sample(Time::ZERO)) {
            Some(Value::Text(t)) if spec.options.contains(&t) => t,
            _ => match &spec.default {
                Value::Text(t) => t.clone(),
                _ => String::new(),
            },
        }
    }

    /// Un des paramètres a des images clés.
    pub fn animated(&self) -> bool {
        self.effect.params.values().any(|p| matches!(p, Param::Animated(_)))
    }
}

/// Où se trouve le son traité : échantillons de la timeline de la séquence.
pub(crate) struct Span {
    pub rate: u32,
    /// Échantillon de la timeline du premier instant du tampon.
    pub first: i64,
    /// Premier échantillon du clip, et le suivant le dernier.
    pub clip_start: i64,
    pub clip_end: i64,
    /// Début du clip, pour l'instant local des paramètres.
    pub clip_time: Time,
}

impl Span {
    /// L'instant (depuis le début du clip) de l'instant `i` du tampon.
    pub fn local(&self, i: usize) -> Time {
        sample_time(self.first + i as i64, self.rate) - self.clip_time
    }
}

/// Instants de contexte (avant, après) que demande toute la chaîne.
pub(crate) fn context(effects: &[Effect], rate: u32) -> (usize, usize) {
    effects.iter().filter_map(|e| find(&e.kind).map(|d| (d, e))).fold((0, 0), |(pre, post), (d, e)| {
        let (a, b) = d.effect.context(&Params { effect: e, specs: &d.params }, rate);
        (pre + a, post + b)
    })
}

/// Applique la chaîne dans l'ordre. Un effet inconnu (projet venu d'une autre
/// version) est sauté et signalé.
pub(crate) fn run(effects: &[Effect], span: &Span, buf: &mut [f32], warn: &mut dyn FnMut(String)) {
    for e in effects {
        match find(&e.kind) {
            Some(d) => d.effect.process(&Params { effect: e, specs: &d.params }, span, buf),
            None => warn(format!("effet audio « {} » inconnu, ignoré", e.kind)),
        }
    }
}

/// Appelle `f(début, fin, instant local)` par paquets de `step` instants du
/// tampon : les paramètres animés y sont relus.
pub(crate) fn blocks(span: &Span, frames: usize, step: usize, mut f: impl FnMut(usize, usize, Time)) {
    let mut i = 0;
    while i < frames {
        let end = (i + step).min(frames);
        f(i, end, span.local(i));
        i = end;
    }
}

/// Décibels → facteur d'amplitude.
pub(crate) fn db(gain: f64) -> f64 {
    10f64.powf(gain / 20.0)
}

pub(crate) fn number(name: &str, default: f64, min: f64, max: f64, description: &str) -> EffectParam {
    EffectParam {
        name: name.into(),
        kind: ParamKind::Number,
        default: Value::Number(default),
        min: Some(min),
        max: Some(max),
        options: Vec::new(),
        pixels: false,
        description: description.into(),
    }
}

pub(crate) fn choice(name: &str, default: &str, options: &[&str], description: &str) -> EffectParam {
    EffectParam {
        name: name.into(),
        kind: ParamKind::Choice,
        default: Value::Text(default.into()),
        min: None,
        max: None,
        options: options.iter().map(|o| o.to_string()).collect(),
        pixels: false,
        description: description.into(),
    }
}

type ChunkKey = (u64, i64);

/// Le son traité d'un clip, par morceaux d'une seconde, gardé tant qu'il sert :
/// la lecture demande des blocs de 20 ms, que l'on ne retraite pas à chaque fois.
/// Clé : (empreinte du clip et de ce qu'il lit, numéro du morceau).
pub struct EffectsCache {
    /// Clé → (échantillons, dernier usage).
    chunks: HashMap<ChunkKey, (Arc<Vec<f32>>, u64)>,
    budget: usize,
    used: usize,
    clock: u64,
}

impl EffectsCache {
    /// `budget_bytes` : mémoire que les morceaux peuvent occuper.
    pub fn new(budget_bytes: usize) -> EffectsCache {
        EffectsCache { chunks: HashMap::new(), budget: budget_bytes, used: 0, clock: 0 }
    }

    pub(crate) fn get(&mut self, key: ChunkKey) -> Option<Arc<Vec<f32>>> {
        self.clock += 1;
        let clock = self.clock;
        self.chunks.get_mut(&key).map(|(samples, used)| {
            *used = clock;
            Arc::clone(samples)
        })
    }

    pub(crate) fn insert(&mut self, key: ChunkKey, samples: Arc<Vec<f32>>) {
        self.clock += 1;
        self.used += samples.len() * 4;
        if let Some((old, _)) = self.chunks.insert(key, (samples, self.clock)) {
            self.used -= old.len() * 4;
        }
        while self.used > self.budget && self.chunks.len() > 1 {
            let oldest = self.chunks.iter().filter(|(k, _)| **k != key).min_by_key(|(_, (_, used))| *used);
            let Some(oldest) = oldest.map(|(k, _)| *k) else { break };
            if let Some((gone, _)) = self.chunks.remove(&oldest) {
                self.used -= gone.len() * 4;
            }
        }
    }
}

/// Nombre d'instants d'un tampon entrelacé.
pub(crate) fn frames(buf: &[f32]) -> usize {
    buf.len() / MIX_CHANNELS
}
