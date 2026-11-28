//! La transcription : le trait que suivent les fournisseurs, et whisper.cpp (`whisper-cli`) en ligne de commande.
//!
//! whisper-cli reçoit un WAV mono à 16 kHz (préparé par l'appelant avec FFmpeg) et écrit un JSON complet
//! (`-ojf`) : des segments avec leurs morceaux de mots (« tokens ») horodatés en millisecondes. Les morceaux
//! sont réunis en mots : un morceau qui commence par une espace ouvre un mot, les autres le prolongent.

use crate::providers::WhisperCli;
use kino_core::{Segment, Time, Transcript, Word, TICKS_PER_SECOND};
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub trait Transcriber: Send + Sync {
    /// Transcrit `audio` (WAV mono, 16 kHz). `language` : `fr`, `en`… ; `None` : détectée. `cancel` arrête au
    /// plus tôt (erreur « arrêté »).
    fn transcribe(&self, audio: &Path, language: Option<&str>, cancel: &AtomicBool) -> Result<Transcript, String>;
}

fn ms(v: &Value) -> Option<Time> {
    v.as_i64().map(|ms| Time(ms * (TICKS_PER_SECOND / 1000)))
}

/// Lit la sortie `-ojf` de whisper-cli.
pub fn parse_whisper_json(text: &str, provider: &str) -> Result<Transcript, String> {
    let doc: Value = serde_json::from_str(text).map_err(|e| format!("sortie de whisper illisible : {e}"))?;
    let language = doc["result"]["language"].as_str().unwrap_or_default().to_owned();
    let items = doc["transcription"].as_array().ok_or("sortie de whisper sans « transcription »")?;
    let mut segments = Vec::new();
    for item in items {
        let (Some(start), Some(end)) = (ms(&item["offsets"]["from"]), ms(&item["offsets"]["to"])) else {
            return Err("segment de whisper sans « offsets »".into());
        };
        let text = item["text"].as_str().unwrap_or_default().trim().to_owned();
        if text.is_empty() {
            continue;
        }
        let mut words: Vec<Word> = Vec::new();
        for token in item["tokens"].as_array().into_iter().flatten() {
            let t = token["text"].as_str().unwrap_or_default();
            if t.is_empty() || (t.starts_with("[_") && t.ends_with(']')) {
                continue;
            }
            let (Some(a), Some(b)) = (ms(&token["offsets"]["from"]), ms(&token["offsets"]["to"])) else { continue };
            let (a, b) = (a.clamp(start, end), b.clamp(start, end).max(a.clamp(start, end)));
            match words.last_mut() {
                Some(w) if !t.starts_with(' ') => {
                    w.text.push_str(t);
                    w.end = w.end.max(b);
                }
                _ => words.push(Word { start: a, end: b, text: t.trim_start().to_owned() }),
            }
        }
        words.retain(|w| !w.text.trim().is_empty());
        segments.push(Segment { start, end: end.max(start), text, words });
    }
    // whisper peut faire se chevaucher deux segments de quelques millisecondes : on les remet bout à bout.
    for i in 1..segments.len() {
        let prev_end = segments[i - 1].end;
        let s = &mut segments[i];
        if s.start < prev_end {
            s.start = prev_end.min(s.end);
            for w in &mut s.words {
                w.start = w.start.max(s.start);
                w.end = w.end.max(w.start);
            }
        }
    }
    let t = Transcript { language, provider: provider.to_owned(), segments };
    t.check()?;
    Ok(t)
}

impl Transcriber for WhisperCli {
    fn transcribe(&self, audio: &Path, language: Option<&str>, cancel: &AtomicBool) -> Result<Transcript, String> {
        let model = self.config().model.clone().ok_or("aucun modèle whisper")?;
        let base = audio.with_extension("whisper");
        let json = base.with_extension("whisper.json");
        let _ = std::fs::remove_file(&json);
        let language = language.or(self.config().language.as_deref()).unwrap_or("auto");
        let mut child = Command::new(self.program())
            .arg("-m")
            .arg(&model)
            .arg("-f")
            .arg(audio)
            .args(["-l", language, "-ojf", "-np", "-of"])
            .arg(&base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{} : {e}", self.program().display()))?;
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("transcription arrêtée".into());
            }
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        if !status.success() {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            let last: Vec<&str> = err.lines().rev().take(3).collect();
            return Err(format!(
                "whisper-cli a échoué ({status}) : {}",
                last.into_iter().rev().collect::<Vec<_>>().join(" ")
            ));
        }
        let text = std::fs::read_to_string(&json).map_err(|e| format!("{} : {e}", json.display()))?;
        let _ = std::fs::remove_file(&json);
        parse_whisper_json(&text, WhisperCli::NAME)
    }
}
