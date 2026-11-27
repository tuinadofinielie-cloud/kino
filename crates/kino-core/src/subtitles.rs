//! Sous-titres au format SRT : lecture et écriture du texte, sans rien
//! toucher au projet. `Command::AddSubtitles` pose les répliques en clips de
//! texte ; [`cues_of_track`] relit ceux d'une piste pour l'export.
//!
//! Un SRT : des blocs séparés par une ligne vide ; un numéro, une ligne
//! `00:00:01,000 --> 00:00:03,500`, puis le texte sur une ou plusieurs lignes.
//! On accepte aussi le point à la place de la virgule, des numéros absents ou
//! faux, une marque d'ordre des octets, des fins de ligne Windows et des
//! balises `<i>`, `<b>`, `<font …>` (retirées : le style est celui de la piste).

use crate::model::{Generator, Project, Source};
use crate::time::{Time, TICKS_PER_SECOND};
use crate::value::Value;
use serde::{Deserialize, Serialize};

/// Une réplique : son texte (lignes séparées par `\n`) de `start` à `end`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub start: Time,
    pub end: Time,
    pub text: String,
}

/// `hh:mm:ss,mmm` (ou avec un point) en temps.
fn timestamp(s: &str) -> Option<Time> {
    let s = s.trim();
    let (hms, ms) = s.split_once([',', '.']).unwrap_or((s, "0"));
    let parts: Vec<&str> = hms.split(':').collect();
    let (h, m, sec) = match parts.as_slice() {
        [h, m, s] => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?, s.parse::<i64>().ok()?),
        [m, s] => (0, m.parse::<i64>().ok()?, s.parse::<i64>().ok()?),
        _ => return None,
    };
    if !ms.chars().all(|c| c.is_ascii_digit()) || ms.is_empty() || ms.len() > 3 || m >= 60 || sec >= 60 || h < 0 {
        return None;
    }
    // « ,5 » vaut 500 ms.
    let ms: i64 = format!("{ms:0<3}").parse().ok()?;
    let total_ms = ((h * 60 + m) * 60 + sec) * 1000 + ms;
    Some(Time(total_ms * (TICKS_PER_SECOND / 1000)))
}

/// Retire les balises `<…>` et `{…}` (styles SSA glissés dans certains SRT).
fn strip_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth: Option<char> = None;
    for c in line.chars() {
        match (depth, c) {
            (None, '<') => depth = Some('>'),
            (None, '{') => depth = Some('}'),
            (Some(end), c) if c == end => depth = None,
            (Some(_), _) => {}
            (None, c) => out.push(c),
        }
    }
    out.trim().to_string()
}

/// Lit un fichier SRT. Une erreur donne la ligne en cause.
pub fn parse_srt(text: &str) -> Result<Vec<Cue>, String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().collect();
    let mut cues = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        // Le numéro (facultatif) puis la ligne des temps.
        let mut at = i;
        if !lines[at].contains("-->") {
            at += 1;
        }
        let Some(times) = lines.get(at).filter(|l| l.contains("-->")) else {
            return Err(format!("ligne {} : « {} » : une ligne `début --> fin` est attendue", at + 1, lines[i].trim()));
        };
        let (a, b) = times.split_once("-->").expect("vu juste avant");
        // Après la fin, des positions (X1:… Y1:…) sont parfois écrites : ignorées.
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (timestamp(a), timestamp(b)) else {
            return Err(format!("ligne {} : temps illisibles « {} »", at + 1, times.trim()));
        };
        if end < start {
            return Err(format!("ligne {} : la fin est avant le début", at + 1));
        }
        let mut text_lines = Vec::new();
        i = at + 1;
        while i < lines.len() && !lines[i].trim().is_empty() {
            let line = strip_tags(lines[i]);
            if !line.is_empty() {
                text_lines.push(line);
            }
            i += 1;
        }
        if !text_lines.is_empty() && end > start {
            cues.push(Cue { start, end, text: text_lines.join("\n") });
        }
    }
    Ok(cues)
}

fn format_time(t: Time) -> String {
    let ms = (t.0.max(0) as i128 * 1000 / TICKS_PER_SECOND as i128) as i64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Écrit des répliques en SRT (numérotées depuis 1, fins de ligne Windows,
/// que tous les lecteurs acceptent).
pub fn write_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (n, cue) in cues.iter().enumerate() {
        out.push_str(&format!("{}\r\n{} --> {}\r\n", n + 1, format_time(cue.start), format_time(cue.end)));
        for line in cue.text.lines() {
            out.push_str(line);
            out.push_str("\r\n");
        }
        out.push_str("\r\n");
    }
    out
}

/// Les clips de texte d'une piste, en répliques (dans l'ordre ; le texte est
/// celui du début du clip). `None` si la piste n'existe pas.
pub fn cues_of_track(project: &Project, track_id: crate::model::Id) -> Option<Vec<Cue>> {
    let track = project.sequences.iter().flat_map(|s| &s.tracks).find(|t| t.id == track_id)?;
    let cues = track
        .clips
        .iter()
        .filter(|c| c.source == Source::Generator(Generator::Text))
        .filter_map(|c| match c.prop("text", Time::ZERO) {
            Some(Value::Text(text)) if !text.trim().is_empty() => Some(Cue { start: c.start, end: c.end(), text }),
            _ => None,
        })
        .collect();
    Some(cues)
}

/// Lit un fichier `.srt` : UTF-8, ou à défaut Windows-1252 / Latin-1 (vieux
/// fichiers), lu octet par octet. Les erreurs commencent par le chemin.
pub fn read_srt_file(path: &std::path::Path) -> Result<Vec<Cue>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{} : {e}", path.display()))?;
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
    parse_srt(&text).map_err(|e| format!("{} : {e}", path.display()))
}
