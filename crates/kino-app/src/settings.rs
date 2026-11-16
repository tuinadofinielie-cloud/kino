//! Les réglages de l'application : `%APPDATA%\Kino\settings.json`.
//!
//! Ce ne sont pas des données de projet : on peut supprimer le fichier, Kino
//! repart des valeurs par défaut. Un fichier illisible n'est jamais écrasé
//! sans être gardé à côté (`settings.json.illisible`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Raccourcis qui diffèrent des valeurs par défaut : identifiant d'action
    /// → raccourcis (« Ctrl+Shift+Z »). Une liste vide : aucun raccourci.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// Projets ouverts ou enregistrés récemment, le plus récent d'abord.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<String>,
    /// Lire les vidéos dans leurs proxys (fabriqués en fond).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proxies: bool,
    /// Programmes proposés dans le terminal (vide : ceux par défaut).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminal_programs: Vec<crate::terminal::Program>,
    /// Les champs que cette version ne connaît pas, gardés tels quels.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// `%APPDATA%\Kino` : réglages (à garder, contrairement au cache).
pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kino")
}

pub fn default_path() -> PathBuf {
    config_dir().join("settings.json")
}

impl Settings {
    /// Lit `path`. Absent : valeurs par défaut. Illisible : copié à côté,
    /// valeurs par défaut, et le message.
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), None),
            Err(e) => return (Settings::default(), Some(format!("réglages {} illisibles : {e}", path.display()))),
        };
        match serde_json::from_str(&text) {
            Ok(settings) => (settings, None),
            Err(e) => {
                let kept = path.with_extension("json.illisible");
                let _ = std::fs::copy(path, &kept);
                let message = format!("réglages {} illisibles ({e}) : copiés dans {}", path.display(), kept.display());
                (Settings::default(), Some(message))
            }
        }
    }

    /// Écrit dans un fichier voisin puis le renomme : jamais de fichier à moitié écrit.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("réglages {} non enregistrés : {e}", path.display());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text + "\n").map_err(fail)?;
        std::fs::rename(&tmp, path).map_err(fail)
    }
}
