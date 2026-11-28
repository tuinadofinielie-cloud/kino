//! Les fournisseurs et leur état.
//!
//! Un fournisseur se décrit (nom, sorte, fonctions) et dit s'il est prêt. Les fonctions elles-mêmes (transcrire,
//! détourer, générer) s'ajoutent étape par étape au trait qui leur correspond ; ici, seulement ce que l'interface
//! et l'outil `list_ai_providers` montrent.

use crate::config::{AiConfig, CommandSpec, HttpProvider, WhisperConfig};
use crate::secrets::{key_name, SecretStore};
use crate::Capability;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// D'où vient le travail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// Un programme connu installé sur la machine (whisper.cpp) : hors ligne.
    Local,
    /// Une ligne de commande décrite par l'utilisateur : hors ligne si le programme l'est.
    Command,
    /// Une API externe : en ligne, souvent payante.
    Http,
    /// Un faux, pour les tests.
    Fake,
}

/// Prêt, ou pourquoi pas (phrase à montrer telle quelle, avec ce qu'il faut faire).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Ready,
    Missing(String),
}

impl Availability {
    pub fn is_ready(&self) -> bool {
        matches!(self, Availability::Ready)
    }
}

pub trait Provider: Send + Sync {
    /// Identifiant (`whisper-cli`, le nom d'une API…).
    fn name(&self) -> &str;
    fn label(&self) -> &str;
    fn kind(&self) -> ProviderKind;
    fn capabilities(&self) -> &[Capability];
    fn availability(&self) -> Availability;
    /// Ce fournisseur sait transcrire.
    fn transcriber(&self) -> Option<&dyn crate::Transcriber> {
        None
    }
    /// Ce fournisseur sait détourer.
    fn segmenter(&self) -> Option<&dyn crate::Segmenter> {
        None
    }
    /// Ce fournisseur sait générer.
    fn generator(&self) -> Option<&dyn crate::Generator> {
        None
    }
}

/// Cherche un programme : un chemin (doit exister), ou un nom cherché dans le PATH (avec `.exe` sous Windows).
pub fn find_program(program: &Path) -> Option<PathBuf> {
    if program.components().count() > 1 || program.is_absolute() {
        return program.is_file().then(|| program.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    let names: Vec<PathBuf> = if cfg!(windows) && program.extension().is_none() {
        vec![program.with_extension("exe"), program.to_path_buf()]
    } else {
        vec![program.to_path_buf()]
    };
    std::env::split_paths(&path).flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| p.is_file())
}

/// whisper.cpp en ligne de commande.
pub struct WhisperCli {
    config: WhisperConfig,
}

impl WhisperCli {
    pub const NAME: &'static str = "whisper-cli";

    pub fn new(config: WhisperConfig) -> WhisperCli {
        WhisperCli { config }
    }

    pub fn program(&self) -> PathBuf {
        self.config.program.clone().unwrap_or_else(|| PathBuf::from(WhisperCli::NAME))
    }

    pub fn config(&self) -> &WhisperConfig {
        &self.config
    }
}

impl Provider for WhisperCli {
    fn name(&self) -> &str {
        WhisperCli::NAME
    }

    fn label(&self) -> &str {
        "whisper.cpp (local)"
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Local
    }

    fn capabilities(&self) -> &[Capability] {
        &[Capability::Transcribe]
    }

    fn transcriber(&self) -> Option<&dyn crate::Transcriber> {
        Some(self)
    }

    fn availability(&self) -> Availability {
        let program = self.program();
        if find_program(&program).is_none() {
            return Availability::Missing(format!(
                "programme {} introuvable : installez whisper.cpp et indiquez le chemin de whisper-cli dans \
                 la fenêtre Intelligence artificielle",
                program.display()
            ));
        }
        match &self.config.model {
            None => Availability::Missing(
                "aucun modèle : téléchargez un modèle ggml (ggml-base.bin, par exemple) et indiquez-le dans \
                 la fenêtre Intelligence artificielle"
                    .into(),
            ),
            Some(model) if !model.is_file() => Availability::Missing(format!("modèle {} introuvable", model.display())),
            Some(_) => Availability::Ready,
        }
    }
}

/// Le programme de détourage décrit par l'utilisateur.
pub struct CommandSegmenter {
    spec: CommandSpec,
    label: String,
}

impl CommandSegmenter {
    pub const NAME: &'static str = "segmenter";

    pub fn new(spec: CommandSpec) -> CommandSegmenter {
        let label = spec.label.clone().unwrap_or_else(|| {
            let stem = spec.program.file_stem().map(|s| s.to_string_lossy().into_owned());
            format!("{} (ligne de commande)", stem.unwrap_or_else(|| "détourage".into()))
        });
        CommandSegmenter { spec, label }
    }

    pub fn spec(&self) -> &CommandSpec {
        &self.spec
    }
}

impl Provider for CommandSegmenter {
    fn name(&self) -> &str {
        CommandSegmenter::NAME
    }

    fn label(&self) -> &str {
        &self.label
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Command
    }

    fn capabilities(&self) -> &[Capability] {
        &[Capability::Segment]
    }

    fn segmenter(&self) -> Option<&dyn crate::Segmenter> {
        Some(self)
    }

    fn availability(&self) -> Availability {
        if find_program(&self.spec.program).is_none() {
            return Availability::Missing(format!("programme {} introuvable", self.spec.program.display()));
        }
        let uses = |w: &str| self.spec.args.iter().any(|a| a.contains(w));
        if !uses("{input}") || !uses("{output}") {
            return Availability::Missing(
                "les arguments doivent contenir {input} (l'image) et {output} (le masque)".into(),
            );
        }
        Availability::Ready
    }
}

/// Une API HTTP décrite dans les réglages.
pub struct Http {
    spec: HttpProvider,
    capabilities: Vec<Capability>,
    unknown: Vec<String>,
    has_key: bool,
    /// Pour lire la clé au moment de l'appel seulement.
    secrets: Arc<dyn SecretStore>,
}

impl Http {
    pub fn new(spec: HttpProvider, secrets: &Arc<dyn SecretStore>) -> Http {
        let mut capabilities = Vec::new();
        let mut unknown = Vec::new();
        for name in &spec.capabilities {
            match Capability::from_name(name) {
                Some(c) => capabilities.push(c),
                None => unknown.push(name.clone()),
            }
        }
        let has_key = matches!(secrets.get(&key_name(&spec.name)), Ok(Some(_)));
        Http { spec, capabilities, unknown, has_key, secrets: Arc::clone(secrets) }
    }

    /// La clé, lue dans le trousseau à l'instant.
    pub(crate) fn key(&self) -> Option<String> {
        self.secrets.get(&key_name(&self.spec.name)).ok().flatten()
    }

    pub fn spec(&self) -> &HttpProvider {
        &self.spec
    }
}

impl Provider for Http {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn label(&self) -> &str {
        self.spec.label()
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Http
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn generator(&self) -> Option<&dyn crate::Generator> {
        Some(self)
    }

    fn availability(&self) -> Availability {
        if !self.unknown.is_empty() {
            return Availability::Missing(format!("fonction inconnue : {}", self.unknown.join(", ")));
        }
        if !(self.spec.url.starts_with("https://") || self.spec.url.starts_with("http://")) {
            return Availability::Missing(format!("adresse {} invalide (http:// ou https://)", self.spec.url));
        }
        if self.spec.key_header.is_some() && !self.has_key {
            return Availability::Missing(
                "pas de clé : enregistrez-la dans la fenêtre Intelligence artificielle (menu Affichage)".into(),
            );
        }
        Availability::Ready
    }
}

/// Les fournisseurs décrits par les réglages : whisper.cpp toujours (même non installé, pour dire quoi faire),
/// le programme de détourage s'il est décrit, puis les API.
pub fn from_config(config: &AiConfig, secrets: &Arc<dyn SecretStore>) -> Vec<Arc<dyn Provider>> {
    let mut list: Vec<Arc<dyn Provider>> = vec![Arc::new(WhisperCli::new(config.whisper.clone()))];
    if let Some(spec) = &config.segmenter {
        list.push(Arc::new(CommandSegmenter::new(spec.clone())));
    }
    for spec in &config.http {
        list.push(Arc::new(Http::new(spec.clone(), secrets)));
    }
    list
}
