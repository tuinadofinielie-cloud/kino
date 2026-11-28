//! La transcription d'un média : ce qui est dit, quand. Les temps sont ceux du média (pas de la séquence) ; on
//! passe de l'un à l'autre à travers les clips qui montrent ce média ([`source_to_sequence`]).
//!
//! Elle est rangée dans le projet (`Media::transcript`), posée par la commande `SetTranscript` : annulable,
//! enregistrée avec le projet, lisible par les agents. La produire (whisper.cpp, une API) n'est pas l'affaire du
//! cœur.

use crate::model::Clip;
use crate::subtitles::Cue;
use crate::time::Time;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    /// Langue parlée (`fr`, `en`…), telle que le fournisseur l'a détectée ou reçue.
    #[serde(default)]
    pub language: String,
    /// Qui l'a faite (`whisper-cli`…), pour mémoire.
    #[serde(default)]
    pub provider: String,
    pub segments: Vec<Segment>,
}

/// Une phrase (ou un morceau de phrase) et ses mots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: Time,
    pub end: Time,
    pub text: String,
    /// Vide si le fournisseur ne donne pas le temps de chaque mot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub start: Time,
    pub end: Time,
    pub text: String,
}

impl Transcript {
    /// Vérifie l'ordre et les bornes ; le message dit ce qui ne va pas.
    pub fn check(&self) -> Result<(), String> {
        let mut last = Time::ZERO;
        for (i, s) in self.segments.iter().enumerate() {
            if s.start < Time::ZERO || s.end < s.start {
                return Err(format!("segment {i} : il faut 0 ≤ début ≤ fin"));
            }
            if s.start < last {
                return Err(format!("segment {i} : les segments doivent être dans l'ordre et ne pas se chevaucher"));
            }
            last = s.end;
            for (j, w) in s.words.iter().enumerate() {
                if w.end < w.start || w.start < s.start || w.end > s.end {
                    return Err(format!("segment {i}, mot {j} : hors de son segment ou à l'envers"));
                }
            }
        }
        Ok(())
    }

    /// Tout le texte, une ligne par segment.
    pub fn text(&self) -> String {
        self.segments.iter().map(|s| s.text.trim()).collect::<Vec<_>>().join("\n")
    }
}

/// L'instant de la séquence où le clip montre l'instant `source` de son média ; `None` s'il ne le montre pas.
/// Seulement pour un clip à vitesse constante, à l'endroit (`exact_mapping`).
pub fn source_to_sequence(clip: &Clip, source: Time) -> Option<Time> {
    if !exact_mapping(clip) {
        return None;
    }
    let offset = source - clip.source_in;
    if offset < Time::ZERO || offset > clip.span() {
        return None;
    }
    let ratio = clip.speed.ratio();
    Some(clip.start + Time((offset.0 as f64 / ratio).round() as i64))
}

/// Vrai si le temps du média se ramène à celui de la séquence par une simple règle de trois : vitesse fixe, à
/// l'endroit, sans rampe.
pub fn exact_mapping(clip: &Clip) -> bool {
    !clip.speed.is_reversed() && !clip.has_ramp()
}

/// Nombre de caractères au plus par ligne de sous-titre, et deux lignes au plus par réplique.
pub const LINE: usize = 42;

/// Les répliques des segments montrés par le clip, en temps de la séquence : coupées en deux lignes de
/// [`LINE`] caractères au plus, et en plusieurs répliques (aux mots, si leurs temps sont connus) pour un segment
/// plus long. Une réplique à cheval sur un bord du clip est rognée au clip.
pub fn clip_cues(clip: &Clip, transcript: &Transcript) -> Vec<Cue> {
    let (lo, hi) = (clip.source_in, clip.source_in + clip.span());
    let mut cues = Vec::new();
    for s in &transcript.segments {
        if s.end <= lo || s.start >= hi {
            continue;
        }
        for (start, end, text) in pieces(s) {
            let (start, end) = (start.max(lo), end.min(hi));
            if end <= start {
                continue;
            }
            let (Some(a), Some(b)) = (source_to_sequence(clip, start), source_to_sequence(clip, end)) else {
                continue;
            };
            cues.push(Cue { start: a, end: b, text: wrap(&text) });
        }
    }
    cues
}

/// Un segment en morceaux d'au plus deux lignes.
fn pieces(s: &Segment) -> Vec<(Time, Time, String)> {
    let text = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= 2 * LINE {
        return vec![(s.start, s.end, text)];
    }
    let mut out = Vec::new();
    if !s.words.is_empty() {
        let mut current: Vec<&Word> = Vec::new();
        for w in &s.words {
            let len: usize = current.iter().map(|w| w.text.trim().chars().count() + 1).sum();
            if !current.is_empty() && len + w.text.trim().chars().count() > 2 * LINE {
                out.push(group(&current));
                current.clear();
            }
            current.push(w);
        }
        if !current.is_empty() {
            out.push(group(&current));
        }
        return out;
    }
    // Sans le temps des mots : le temps partagé au prorata des caractères.
    let words: Vec<&str> = text.split(' ').collect();
    let total = text.chars().count().max(1) as f64;
    let span = (s.end - s.start).0 as f64;
    let (mut start, mut done, mut line) = (s.start, 0usize, String::new());
    for (i, w) in words.iter().enumerate() {
        let next = if line.is_empty() { w.to_string() } else { format!("{line} {w}") };
        if next.chars().count() > 2 * LINE && !line.is_empty() {
            done += line.chars().count() + 1;
            let end = s.start + Time((span * done as f64 / total) as i64);
            out.push((start, end, std::mem::take(&mut line)));
            start = end;
            line = w.to_string();
        } else {
            line = next;
        }
        if i + 1 == words.len() {
            out.push((start, s.end, std::mem::take(&mut line)));
        }
    }
    out
}

fn group(words: &[&Word]) -> (Time, Time, String) {
    let text = words.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
    (words[0].start, words[words.len() - 1].end, text)
}

/// Deux lignes équilibrées si le texte dépasse une ligne.
fn wrap(text: &str) -> String {
    if text.chars().count() <= LINE {
        return text.to_owned();
    }
    let half = text.chars().count() / 2;
    let spaces: Vec<usize> = text.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect();
    let Some(&cut) = spaces.iter().min_by_key(|&&i| (text[..i].chars().count() as i64 - half as i64).abs()) else {
        return text.to_owned();
    };
    format!("{}\n{}", &text[..cut], &text[cut + 1..])
}

/// Un mot désigné par son segment et sa place dans le segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WordRef {
    pub segment: usize,
    pub word: usize,
}

/// Un mot ramené à l'essentiel pour comparer : minuscules, sans ponctuation autour.
fn plain(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Les mots qui forment `text` (comparés sans casse ni ponctuation), première occurrence ; `None` si absent.
/// Seulement pour une transcription qui a le temps de ses mots.
pub fn find_words(transcript: &Transcript, text: &str) -> Option<Vec<WordRef>> {
    let wanted: Vec<String> = text.split_whitespace().map(plain).filter(|w| !w.is_empty()).collect();
    if wanted.is_empty() {
        return None;
    }
    let all: Vec<(WordRef, String)> = transcript
        .segments
        .iter()
        .enumerate()
        .flat_map(|(s, seg)| {
            seg.words.iter().enumerate().map(move |(w, word)| (WordRef { segment: s, word: w }, plain(&word.text)))
        })
        .filter(|(_, p)| !p.is_empty())
        .collect();
    all.windows(wanted.len())
        .find(|win| win.iter().zip(&wanted).all(|((_, a), b)| a == b))
        .map(|win| win.iter().map(|(r, _)| *r).collect())
}

/// Les plages de la séquence où le clip fait entendre ces mots, élargies de `padding` de chaque côté (sans
/// déborder sur les mots voisins gardés) ; des mots qui se suivent donnent une seule plage.
pub fn word_ranges(
    clip: &Clip,
    transcript: &Transcript,
    picks: &[WordRef],
    padding: Time,
) -> Result<Vec<crate::TimeRange>, String> {
    if !exact_mapping(clip) {
        return Err(format!(
            "le clip {} est à l'envers ou a une rampe de vitesse : le texte ne s'y place pas simplement",
            clip.id
        ));
    }
    let flat: Vec<(WordRef, &Word)> = transcript
        .segments
        .iter()
        .enumerate()
        .flat_map(|(s, seg)| seg.words.iter().enumerate().map(move |(w, word)| (WordRef { segment: s, word: w }, word)))
        .collect();
    for p in picks {
        if !flat.iter().any(|(r, _)| r == p) {
            return Err(format!("mot {}.{} introuvable", p.segment, p.word));
        }
    }
    let picked = |i: usize| picks.contains(&flat[i].0);
    let (lo, hi) = (clip.source_in, clip.source_in + clip.span());
    let mut ranges: Vec<(Time, Time)> = Vec::new();
    let mut i = 0;
    while i < flat.len() {
        if !picked(i) {
            i += 1;
            continue;
        }
        // Une suite de mots choisis qui se suivent : retirée d'un bloc, pauses comprises.
        let first = i;
        while i + 1 < flat.len() && picked(i + 1) {
            i += 1;
        }
        let (a, b) = (flat[first].1, flat[i].1);
        // La marge s'arrête aux mots gardés de part et d'autre.
        let before = first.checked_sub(1).map(|k| flat[k].1.end.min(a.start)).unwrap_or(Time::ZERO);
        let after = flat.get(i + 1).map(|(_, n)| n.start.max(b.end));
        let start = (a.start - padding).max(before).max(lo);
        let end = after.map_or(b.end + padding, |n| (b.end + padding).min(n)).min(hi);
        i += 1;
        if end <= start {
            continue;
        }
        let (Some(x), Some(y)) = (source_to_sequence(clip, start), source_to_sequence(clip, end)) else { continue };
        ranges.push((x, y));
    }
    if ranges.is_empty() {
        return Err(format!("aucun de ces mots n'est montré par le clip {}", clip.id));
    }
    Ok(ranges.into_iter().map(|(start, end)| crate::TimeRange { start, end }).collect())
}
