//! L'IA intégrée de Kino.
//!
//! Un **fournisseur** sait faire une ou plusieurs choses (`Capability`) : transcrire, détourer, générer une image…
//! Il est d'une des trois sortes de `ProviderKind` : un programme installé sur la machine (whisper.cpp), une
//! ligne de commande choisie par l'utilisateur, ou une API HTTP externe. Chacun dit s'il est prêt, et sinon
//! pourquoi (`Availability::Missing`) : sans fournisseur prêt, la fonction est grisée avec cette explication.
//!
//! Les réglages (`AiConfig`, `%APPDATA%\Kino\ai.json`) ne contiennent jamais de clé : les clés passent par un
//! `SecretStore` (le trousseau du système dans l'application, la mémoire dans les tests).
//!
//! Toute fonction d'IA finit en commandes ordinaires du cœur, appliquées en un seul lot.

pub mod config;
pub mod fake;
pub mod generate;
pub mod providers;
pub mod secrets;
pub mod segment;
pub mod transcribe;

pub use config::{AiConfig, CommandSpec, HttpProvider, WhisperConfig};
pub use generate::Generator;
pub use providers::{find_program, Availability, Provider, ProviderKind};
pub use secrets::{MemoryStore, SecretStore, SystemStore};
pub use segment::Segmenter;
pub use transcribe::{parse_whisper_json, Transcriber};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Ce qu'un fournisseur sait faire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// La parole d'un média en texte horodaté.
    Transcribe,
    /// Le sujet d'une image séparé de son arrière-plan.
    Segment,
    GenerateImage,
    GenerateVoice,
    GenerateMusic,
    GenerateVideo,
}

impl Capability {
    pub const ALL: [Capability; 6] = [
        Capability::Transcribe,
        Capability::Segment,
        Capability::GenerateImage,
        Capability::GenerateVoice,
        Capability::GenerateMusic,
        Capability::GenerateVideo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Capability::Transcribe => "Transcription",
            Capability::Segment => "Détourage",
            Capability::GenerateImage => "Génération d'images",
            Capability::GenerateVoice => "Génération de voix",
            Capability::GenerateMusic => "Génération de musique",
            Capability::GenerateVideo => "Génération de vidéo",
        }
    }

    /// Le nom dans les réglages et les outils (`transcribe`, `generate_image`…).
    pub fn name(self) -> &'static str {
        match self {
            Capability::Transcribe => "transcribe",
            Capability::Segment => "segment",
            Capability::GenerateImage => "generate_image",
            Capability::GenerateVoice => "generate_voice",
            Capability::GenerateMusic => "generate_music",
            Capability::GenerateVideo => "generate_video",
        }
    }

    pub fn from_name(name: &str) -> Option<Capability> {
        Capability::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// `%APPDATA%\Kino\ai.json`.
pub fn default_config_path() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kino").join("ai.json")
}

/// Les fournisseurs d'IA : réglages, clés, et fournisseurs ajoutés par le programme (les faux des tests).
#[derive(Clone)]
pub struct Ai {
    config: AiConfig,
    secrets: Arc<dyn SecretStore>,
    extra: Vec<Arc<dyn Provider>>,
}

impl std::fmt::Debug for Ai {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ai").field("config", &self.config).field("extra", &self.extra.len()).finish()
    }
}

impl Default for Ai {
    /// Réglages par défaut, clés en mémoire : rien n'est lu ni écrit sur la machine.
    fn default() -> Ai {
        Ai::new(AiConfig::default(), Arc::new(MemoryStore::default()))
    }
}

impl Ai {
    pub fn new(config: AiConfig, secrets: Arc<dyn SecretStore>) -> Ai {
        Ai { config, secrets, extra: Vec::new() }
    }

    /// Lit les réglages de `path` (absent : valeurs par défaut) ; renvoie aussi les problèmes à signaler.
    pub fn load(path: &Path, secrets: Arc<dyn SecretStore>) -> (Ai, Vec<String>) {
        let (config, problems) = AiConfig::load(path);
        (Ai::new(config, secrets), problems)
    }

    pub fn config(&self) -> &AiConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: AiConfig) {
        self.config = config;
    }

    pub fn secrets(&self) -> &Arc<dyn SecretStore> {
        &self.secrets
    }

    /// Ajoute un fournisseur qui ne vient pas des réglages (un faux, dans les tests). Il passe avant les autres.
    pub fn with_provider(mut self, provider: Arc<dyn Provider>) -> Ai {
        self.extra.push(provider);
        self
    }

    /// Tous les fournisseurs : ceux ajoutés, puis ceux des réglages.
    pub fn providers(&self) -> Vec<Arc<dyn Provider>> {
        let mut list = self.extra.clone();
        list.extend(providers::from_config(&self.config, &self.secrets));
        list
    }

    /// Le fournisseur à utiliser pour `capability` : celui choisi dans les réglages s'il est prêt, sinon le premier
    /// prêt. Sans fournisseur prêt, l'explication à montrer (« Transcription : … »), pour une fonction grisée ou
    /// l'erreur d'un outil.
    pub fn pick(&self, capability: Capability) -> Result<Arc<dyn Provider>, String> {
        self.choose(capability).map_err(|why| format!("{} : {why}", capability.label()))
    }

    /// Pourquoi `capability` n'est pas prête, sans le nom de la fonction (pour une ligne qui le montre déjà) ;
    /// `None` si elle l'est.
    pub fn why_not(&self, capability: Capability) -> Option<String> {
        self.choose(capability).err()
    }

    fn choose(&self, capability: Capability) -> Result<Arc<dyn Provider>, String> {
        let candidates: Vec<_> =
            self.providers().into_iter().filter(|p| p.capabilities().contains(&capability)).collect();
        if let Some(name) = self.config.choice.get(capability.name()) {
            return match candidates.iter().find(|p| p.name() == name) {
                Some(p) => match p.availability() {
                    Availability::Ready => Ok(p.clone()),
                    Availability::Missing(why) => {
                        Err(format!("le fournisseur choisi, {}, n'est pas prêt : {why}", p.label()))
                    }
                },
                None => Err(format!("le fournisseur choisi dans les réglages, « {name} », n'existe pas")),
            };
        }
        let mut reasons = Vec::new();
        for p in &candidates {
            match p.availability() {
                Availability::Ready => return Ok(p.clone()),
                Availability::Missing(why) => reasons.push(format!("{} : {why}", p.label())),
            }
        }
        if reasons.is_empty() {
            Err("aucun fournisseur configuré (fenêtre Intelligence artificielle, menu Affichage)".into())
        } else {
            Err(reasons.join(" ; "))
        }
    }

    /// Le transcripteur à utiliser (voir [`Ai::pick`]).
    pub fn transcriber(&self) -> Result<Arc<dyn Provider>, String> {
        let p = self.pick(Capability::Transcribe)?;
        match p.transcriber() {
            Some(_) => Ok(p),
            None => Err(format!("{} ne sait pas encore transcrire", p.label())),
        }
    }

    /// Le détoureur à utiliser (voir [`Ai::pick`]).
    pub fn segmenter(&self) -> Result<Arc<dyn Provider>, String> {
        let p = self.pick(Capability::Segment)?;
        match p.segmenter() {
            Some(_) => Ok(p),
            None => Err(format!("{} ne sait pas encore détourer", p.label())),
        }
    }

    /// Le générateur à utiliser pour `capability` (une des fonctions `generate_*`).
    pub fn generator(&self, capability: Capability) -> Result<Arc<dyn Provider>, String> {
        let p = self.pick(capability)?;
        match p.generator() {
            Some(_) => Ok(p),
            None => Err(format!("{} ne sait pas encore générer", p.label())),
        }
    }

    /// Enregistre la clé d'un fournisseur HTTP dans le trousseau (jamais dans les réglages).
    pub fn set_key(&self, provider: &str, key: &str) -> Result<(), String> {
        self.secrets.set(&secrets::key_name(provider), key)
    }

    pub fn remove_key(&self, provider: &str) -> Result<(), String> {
        self.secrets.delete(&secrets::key_name(provider))
    }

    /// Une clé est-elle enregistrée pour ce fournisseur ? (La clé elle-même n'est jamais renvoyée.)
    pub fn has_key(&self, provider: &str) -> bool {
        matches!(self.secrets.get(&secrets::key_name(provider)), Ok(Some(_)))
    }

    /// L'état de tout, pour l'outil `list_ai_providers` et l'interface. Aucune clé n'y figure.
    pub fn describe(&self) -> Value {
        let providers = self.providers();
        let capabilities: Vec<Value> = Capability::ALL
            .into_iter()
            .map(|c| match self.pick(c) {
                Ok(p) => json!({ "capability": c.name(), "label": c.label(), "ready": true, "provider": p.name() }),
                Err(why) => json!({ "capability": c.name(), "label": c.label(), "ready": false, "explanation": why }),
            })
            .collect();
        let providers: Vec<Value> = providers
            .iter()
            .map(|p| {
                let caps: Vec<_> = p.capabilities().iter().map(|c| c.name()).collect();
                let mut v = json!({
                    "name": p.name(),
                    "label": p.label(),
                    "kind": p.kind(),
                    "capabilities": caps,
                    "ready": p.availability().is_ready(),
                });
                if let Availability::Missing(why) = p.availability() {
                    v["explanation"] = json!(why);
                }
                v
            })
            .collect();
        json!({ "capabilities": capabilities, "providers": providers, "keys": self.secrets.describe() })
    }
}
