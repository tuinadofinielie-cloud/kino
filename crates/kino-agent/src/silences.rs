//! Les silences d'une séquence : ce qu'on entend (le mixage, effets et volumes compris), repéré par
//! `kino_analysis::silence`, puis retiré avec la commande ordinaire `RemoveRanges` (un seul Ctrl+Z).

use kino_analysis::silence::{SilenceDetector, SilenceOptions};
use kino_core::{Command, Id, Project, Time, TimeRange};
use kino_render::{mix_sequence, sample_at, MediaSounds, MIX_CHANNELS};
use serde_json::Value;

const RATE: u32 = 48_000;
/// Mixé par morceaux de 10 s : une longue séquence ne tient jamais entière en mémoire.
const CHUNK: usize = 10 * RATE as usize;

/// Les silences de la séquence, et les avertissements du mixage (médias illisibles…).
pub fn detect(
    project: &Project,
    sequence_id: Id,
    options: SilenceOptions,
) -> Result<(Vec<TimeRange>, Vec<String>), String> {
    let seq = project.sequence(sequence_id).ok_or(format!("séquence {sequence_id} introuvable"))?;
    let total = sample_at(seq.duration(), RATE) as usize;
    let mut sounds = MediaSounds::new(256 << 20);
    let mut detector = SilenceDetector::new(RATE, MIX_CHANNELS, options);
    let mut warnings: Vec<String> = Vec::new();
    let mut first = 0;
    while first < total {
        let frames = CHUNK.min(total - first);
        let mixed = mix_sequence(project, sequence_id, first as i64, frames, RATE, &mut sounds).map_err(|e| e.0)?;
        for w in mixed.warnings {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        detector.push(&mixed.samples);
        first += frames;
    }
    Ok((detector.finish(), warnings))
}

/// Les réglages lus dans les arguments d'un outil (`threshold_db`, `min_duration`, `padding`).
pub fn options(args: &Value) -> Result<SilenceOptions, String> {
    let mut o = SilenceOptions::default();
    let number = |name: &str| -> Result<Option<f64>, String> {
        match args.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or(format!("`{name}` : un nombre")),
        }
    };
    if let Some(db) = number("threshold_db")? {
        if !(-120.0..=0.0).contains(&db) {
            return Err("`threshold_db` : de -120 à 0 dB".into());
        }
        o.threshold_db = db;
    }
    if let Some(s) = number("min_duration")? {
        if s < 0.05 {
            return Err("`min_duration` : au moins 0,05 s".into());
        }
        o.min_duration = Time::from_secs(s);
    }
    if let Some(s) = number("padding")? {
        if s < 0.0 {
            return Err("`padding` : positif".into());
        }
        o.padding = Time::from_secs(s);
    }
    if o.padding + o.padding >= o.min_duration {
        return Err("`padding` doit être moins de la moitié de `min_duration` (sinon rien ne serait retiré)".into());
    }
    Ok(o)
}

/// La commande qui retire ces silences.
pub fn removal(sequence_id: Id, silences: &[TimeRange]) -> Command {
    Command::RemoveRanges { sequence_id: Some(sequence_id), ranges: silences.to_vec() }
}
