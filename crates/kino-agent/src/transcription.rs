//! Transcrire un média : son extrait par FFmpeg (WAV mono à 16 kHz), passé au transcripteur choisi dans les
//! réglages de l'IA, et le résultat posé par la commande ordinaire `SetTranscript` (un seul Ctrl+Z).

use kino_ai::Ai;
use kino_core::{Command, Id, Project};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// Un fichier temporaire effacé quand on le lâche.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// La commande qui pose la transcription du média `media_id`.
pub fn transcribe(
    ai: &Ai,
    project: &Project,
    media_id: Id,
    language: Option<&str>,
    cancel: &AtomicBool,
) -> Result<Command, String> {
    let media = project.media(media_id).ok_or(format!("média {media_id} introuvable"))?;
    if media.has_audio == Some(false) {
        return Err(format!("le média {media_id} n'a pas de son : rien à transcrire"));
    }
    let provider = ai.transcriber()?;
    let transcriber = provider.transcriber().ok_or("ce fournisseur ne transcrit pas")?;
    let wav = Temp(std::env::temp_dir().join(format!("kino-transcription-{}-{media_id}.wav", std::process::id())));
    let out = kino_media::ffmpeg_command()
        .args(["-v", "error", "-y", "-i"])
        .arg(&media.path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&wav.0)
        .output()
        .map_err(|e| format!("ffmpeg : {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{} : son illisible ({})", media.path, err.trim()));
    }
    let transcript = transcriber.transcribe(&wav.0, language, cancel)?;
    Ok(Command::SetTranscript { media_id, transcript: Some(transcript) })
}
