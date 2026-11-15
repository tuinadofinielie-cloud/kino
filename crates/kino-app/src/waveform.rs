//! Les formes d'onde : la crête du son par centième de seconde, calculée une
//! fois par fichier dans le fil de la bibliothèque et gardée dans le cache.

use kino_core::{Time, TICKS_PER_SECOND};
use std::path::Path;

/// Crêtes par seconde de son.
pub const PEAKS_PER_SEC: u32 = 100;
/// Fréquence de décodage : assez pour voir les attaques, peu de données.
const RATE: u32 = 8_000;
/// Décodé par morceaux : une heure de son ne passe jamais en mémoire d'un coup.
const CHUNK_SECS: f64 = 60.0;

/// La crête de chaque centième de seconde, de 0 (silence) à 255 (pleine échelle).
#[derive(Clone, PartialEq, Eq)]
pub struct Peaks {
    pub values: Vec<u8>,
}

impl std::fmt::Debug for Peaks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Peaks({} valeurs)", self.values.len())
    }
}

impl Peaks {
    /// La plus haute crête entre `from` et `to` (instants de la source), de 0 à 1.
    pub fn max(&self, from: Time, to: Time) -> f32 {
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        let index = |t: Time| (t.0.max(0) as i128 * PEAKS_PER_SEC as i128 / TICKS_PER_SECOND as i128) as usize;
        let (a, b) = (index(from), index(to).max(index(from) + 1).min(self.values.len()));
        self.values.get(a..b).and_then(|s| s.iter().max()).map_or(0.0, |&v| v as f32 / 255.0)
    }

    pub fn duration(&self) -> Time {
        Time(self.values.len() as i64 * TICKS_PER_SECOND / PEAKS_PER_SEC as i64)
    }

    /// Format du cache : `KWF1`, nombre de valeurs (u32 petit-boutiste), valeurs.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(8 + self.values.len());
        bytes.extend_from_slice(b"KWF1");
        bytes.extend_from_slice(&(self.values.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&self.values);
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Peaks> {
        let header = bytes.get(..8)?;
        if &header[..4] != b"KWF1" {
            return None;
        }
        let len = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
        let values = bytes[8..].to_vec();
        (values.len() == len).then_some(Peaks { values })
    }
}

/// Les crêtes du son de `path` (premier flux audio, canaux mêlés).
pub fn compute(path: &Path) -> Result<Peaks, String> {
    let info = kino_media::probe(path).map_err(|e| e.to_string())?;
    let duration = info.duration.ok_or("durée inconnue")?;
    let per_peak = (RATE / PEAKS_PER_SEC) as usize;
    let chunk = Time::from_secs(CHUNK_SECS);
    let mut values = Vec::new();
    let mut start = Time::ZERO;
    while start < duration {
        let len = (duration - start).min(chunk);
        let buffer = kino_media::audio(path, &info, start, len, RATE, 1).map_err(|e| e.to_string())?;
        for block in buffer.samples.chunks(per_peak) {
            let peak = block.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            values.push((peak.min(1.0) * 255.0).round() as u8);
        }
        start = start + len;
    }
    Ok(Peaks { values })
}
