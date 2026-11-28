//! Faux fournisseurs pour les tests : aucune machine, aucun modèle, aucun réseau. Ils rendent des réponses
//! écrites d'avance.

use crate::providers::{Availability, Provider, ProviderKind};
use crate::{Capability, Segmenter, Transcriber};
use kino_core::Transcript;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub struct Fake {
    name: String,
    capabilities: Vec<Capability>,
    availability: Availability,
    transcript: Option<Transcript>,
    /// Le masque que rend le faux détoureur, pour toute image.
    mask: Option<PathBuf>,
    /// Nombre d'appels reçus (transcriptions…).
    calls: AtomicUsize,
}

impl Fake {
    /// Un faux prêt pour ces fonctions.
    pub fn ready(name: &str, capabilities: &[Capability]) -> Fake {
        Fake {
            name: name.into(),
            capabilities: capabilities.to_vec(),
            availability: Availability::Ready,
            transcript: None,
            mask: None,
            calls: AtomicUsize::new(0),
        }
    }

    /// Un faux qui n'est pas prêt, avec l'explication donnée.
    pub fn missing(name: &str, capabilities: &[Capability], why: &str) -> Fake {
        Fake { availability: Availability::Missing(why.into()), ..Fake::ready(name, capabilities) }
    }

    /// Un faux transcripteur qui rend toujours `transcript` (son `provider` remplacé par le nom du faux).
    pub fn transcriber(name: &str, transcript: Transcript) -> Fake {
        Fake { transcript: Some(transcript), ..Fake::ready(name, &[Capability::Transcribe]) }
    }

    /// Un faux détoureur qui rend toujours le masque `mask` (un PNG).
    pub fn segmenter(name: &str, mask: PathBuf) -> Fake {
        Fake { mask: Some(mask), ..Fake::ready(name, &[Capability::Segment]) }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

impl Provider for Fake {
    fn name(&self) -> &str {
        &self.name
    }

    fn label(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Fake
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn availability(&self) -> Availability {
        self.availability.clone()
    }

    fn transcriber(&self) -> Option<&dyn Transcriber> {
        self.transcript.as_ref().map(|_| self as &dyn Transcriber)
    }

    fn segmenter(&self) -> Option<&dyn Segmenter> {
        self.mask.as_ref().map(|_| self as &dyn Segmenter)
    }
}

impl Segmenter for Fake {
    fn segment(&self, input: &Path, output: &Path, cancel: &AtomicBool) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if cancel.load(Ordering::Relaxed) {
            return Err("détourage arrêté".into());
        }
        if !input.is_file() {
            return Err(format!("{} : image introuvable", input.display()));
        }
        let mask = self.mask.as_ref().ok_or("ce faux ne détoure pas")?;
        std::fs::copy(mask, output).map(|_| ()).map_err(|e| e.to_string())
    }
}

impl Transcriber for Fake {
    fn transcribe(&self, audio: &Path, _language: Option<&str>, cancel: &AtomicBool) -> Result<Transcript, String> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if cancel.load(Ordering::Relaxed) {
            return Err("transcription arrêtée".into());
        }
        if !audio.is_file() {
            return Err(format!("{} : son introuvable", audio.display()));
        }
        let mut t = self.transcript.clone().ok_or("ce faux ne transcrit pas")?;
        t.provider = self.name.clone();
        Ok(t)
    }
}
