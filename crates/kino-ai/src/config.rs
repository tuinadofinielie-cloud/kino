//! Les réglages de l'IA : `%APPDATA%\Kino\ai.json`.
//!
//! Chemins des programmes, modèles, API HTTP décrites, fournisseur choisi par fonction. **Jamais de clé** : elles
//! sont dans le trousseau du système. Une clé écrite à la main dans le fichier est signalée, ignorée, et disparaît
//! au prochain enregistrement.
//! Comme `settings.json` : un fichier illisible est gardé à côté, jamais écrasé.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AiConfig {
    /// Fournisseur choisi par fonction (`"transcribe": "whisper-cli"`). Sans choix : le premier prêt.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub choice: BTreeMap<String, String>,
    /// La transcription locale par whisper.cpp.
    #[serde(default, skip_serializing_if = "WhisperConfig::is_empty")]
    pub whisper: WhisperConfig,
    /// Le programme de détourage : lancé une fois par image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segmenter: Option<CommandSpec>,
    /// Les API HTTP de génération.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub http: Vec<HttpProvider>,
    /// Les champs que cette version ne connaît pas, gardés tels quels.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}

/// whisper.cpp : `whisper-cli` (anciennement `main`) et un modèle `ggml-*.bin`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WhisperConfig {
    /// Le programme (chemin, ou nom cherché dans le PATH). Par défaut `whisper-cli`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// Le fichier du modèle (`ggml-base.bin`…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<PathBuf>,
    /// Langue parlée (`fr`, `en`…). Par défaut : détectée.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

impl WhisperConfig {
    fn is_empty(&self) -> bool {
        self == &WhisperConfig::default()
    }
}

/// Une ligne de commande : le programme et ses arguments. Dans les arguments, `{input}` et `{output}` sont
/// remplacés par les chemins des fichiers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    /// Nom affiché (par défaut : celui du programme).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Le programme écrit l'image détourée (le masque est sa transparence) plutôt qu'un masque en gris.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mask_from_alpha: bool,
}

/// Une API HTTP externe. La clé va dans l'en-tête `key_header`, précédée de `key_prefix` ; elle est lue dans le
/// trousseau sous le nom du fournisseur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpProvider {
    /// Identifiant : minuscules, chiffres, `-` et `_`.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Ce qu'elle génère (`generate_image`, `generate_voice`…).
    pub capabilities: Vec<String>,
    /// Adresse de la requête.
    pub url: String,
    /// En-tête qui porte la clé (par défaut `Authorization`). `null` : pas de clé (un serveur local).
    #[serde(default = "default_key_header")]
    pub key_header: Option<String>,
    /// Mot devant la clé (par défaut `Bearer`).
    #[serde(default = "default_key_prefix")]
    pub key_prefix: String,
    /// Forme de la requête et de la réponse (étape 7.8), gardée telle quelle.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_key_header() -> Option<String> {
    Some("Authorization".into())
}

fn default_key_prefix() -> String {
    "Bearer".into()
}

impl HttpProvider {
    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }
}

/// Un nom de champ qui ressemble à une clé : `api_key`, `X-Api-Key`, `Authorization`, `token`, `secret`,
/// `password`… (`key_header` et `key_prefix` sont des réglages, pas des clés). Les en-têtes d'une API (`headers`)
/// sont vérifiés comme le reste : une clé ne s'y écrit pas non plus.
fn looks_like_secret(field: &str) -> bool {
    let f = field.to_ascii_lowercase();
    if f == "key_header" || f == "key_prefix" {
        return false;
    }
    f == "key"
        || f == "authorization"
        || ["api_key", "api-key", "apikey", "token", "secret", "password", "bearer"].iter().any(|w| f.contains(w))
}

/// Retire de `value` les champs qui ressemblent à une clé, et note leur chemin.
fn strip_secrets(value: &mut Value, path: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            map.retain(|k, v| {
                let here = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                if looks_like_secret(k) && !v.is_null() {
                    found.push(here);
                    return false;
                }
                strip_secrets(v, &here, found);
                true
            });
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                strip_secrets(v, &format!("{path}[{i}]"), found);
            }
        }
        _ => {}
    }
}

impl AiConfig {
    /// Lit `path`. Absent : valeurs par défaut. Renvoie aussi les problèmes à signaler : fichier illisible (copié
    /// à côté), champ qui ressemble à une clé.
    pub fn load(path: &Path) -> (AiConfig, Vec<String>) {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (AiConfig::default(), Vec::new()),
            Err(e) => return (AiConfig::default(), vec![format!("réglages {} illisibles : {e}", path.display())]),
        };
        AiConfig::parse(&text, path)
    }

    fn parse(text: &str, path: &Path) -> (AiConfig, Vec<String>) {
        let mut problems = Vec::new();
        let mut raw: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => return (AiConfig::default(), vec![AiConfig::keep_unreadable(path, &e.to_string())]),
        };
        let mut found = Vec::new();
        strip_secrets(&mut raw, "", &mut found);
        if !found.is_empty() {
            problems.push(format!(
                "{} contient ce qui ressemble à une clé ({}) : elle n'est ni lue ni réécrite. Enregistrez-la dans la fenêtre Intelligence artificielle (menu Affichage) \
                 (trousseau de Windows) et retirez-la du fichier.",
                path.display(),
                found.join(", ")
            ));
        }
        match serde_json::from_value::<AiConfig>(raw) {
            Ok(config) => (config, problems),
            Err(e) => {
                problems.push(AiConfig::keep_unreadable(path, &e.to_string()));
                (AiConfig::default(), problems)
            }
        }
    }

    fn keep_unreadable(path: &Path, error: &str) -> String {
        let kept = path.with_extension("json.illisible");
        let _ = std::fs::copy(path, &kept);
        format!("réglages {} illisibles ({error}) : copiés dans {}", path.display(), kept.display())
    }

    /// Écrit dans un fichier voisin puis le renomme : jamais de fichier à moitié écrit.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text + "\n").map_err(|e| format!("{} : {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{} : {e}", path.display()))
    }
}
