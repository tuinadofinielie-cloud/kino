//! Le détourage : un fournisseur reçoit une image (PNG) et écrit le masque du sujet (PNG, blanc = sujet). Le
//! programme de l'utilisateur (`CommandSegmenter`) est lancé une fois par image, avec `{input}` et `{output}`
//! remplacés par les chemins ; s'il écrit l'image détourée plutôt qu'un masque, `mask_from_alpha` dit de prendre
//! sa transparence.

use crate::providers::CommandSegmenter;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub trait Segmenter: Send + Sync {
    /// Écrit dans `output` le masque du sujet de l'image `input`.
    fn segment(&self, input: &Path, output: &Path, cancel: &AtomicBool) -> Result<(), String>;

    /// Vrai si la sortie est l'image détourée (le masque est sa transparence) plutôt qu'un masque en gris.
    fn mask_from_alpha(&self) -> bool {
        false
    }
}

impl Segmenter for CommandSegmenter {
    fn segment(&self, input: &Path, output: &Path, cancel: &AtomicBool) -> Result<(), String> {
        let spec = self.spec();
        let args: Vec<String> = spec
            .args
            .iter()
            .map(|a| a.replace("{input}", &input.to_string_lossy()).replace("{output}", &output.to_string_lossy()))
            .collect();
        let _ = std::fs::remove_file(output);
        let mut child = Command::new(&spec.program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{} : {e}", spec.program.display()))?;
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("détourage arrêté".into());
            }
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        if !status.success() {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            let last: Vec<&str> = err.lines().rev().take(3).collect();
            let last: Vec<&str> = last.into_iter().rev().collect();
            return Err(format!("{} a échoué ({status}) : {}", spec.program.display(), last.join(" ")));
        }
        if !output.is_file() {
            return Err(format!("{} n'a pas écrit {}", spec.program.display(), output.display()));
        }
        Ok(())
    }

    fn mask_from_alpha(&self) -> bool {
        self.spec().mask_from_alpha
    }
}
