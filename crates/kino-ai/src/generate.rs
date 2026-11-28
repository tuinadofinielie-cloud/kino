//! La génération (image, voix, musique, vidéo) par une API HTTP décrite dans `ai.json` : aucune API n'est écrite
//! en dur. La description dit où envoyer la requête, sa forme (JSON où `{prompt}` est remplacé par la demande) et
//! où trouver le résultat dans la réponse :
//!
//! ```json
//! { "name": "images", "capabilities": ["generate_image"], "url": "https://api.exemple.com/v1/images",
//!   "request": { "prompt": "{prompt}", "size": "1024x1024" },
//!   "response": { "base64": "data.0.b64_json" }, "extension": "png" }
//! ```
//!
//! `response` : `{"base64": chemin}` (le fichier encodé dans le JSON), `{"url": chemin}` (une adresse à
//! télécharger), ou absent (la réponse est le fichier lui-même). La clé, lue dans le trousseau au moment de
//! l'appel, va dans l'en-tête `key_header` après `key_prefix` ; elle n'est jamais écrite ailleurs.

use crate::providers::Http;
use crate::Capability;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub trait Generator: Send + Sync {
    /// Génère d'après `prompt` et écrit le fichier dans `dir` ; renvoie son chemin.
    fn generate(&self, capability: Capability, prompt: &str, dir: &Path) -> Result<PathBuf, String>;
}

/// Remplace `{prompt}` dans toutes les chaînes du modèle de requête.
fn fill(template: &Value, prompt: &str) -> Value {
    match template {
        Value::String(s) => Value::String(s.replace("{prompt}", prompt)),
        Value::Array(items) => Value::Array(items.iter().map(|v| fill(v, prompt)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), fill(v, prompt))).collect()),
        other => other.clone(),
    }
}

/// `data.0.b64_json` : clés d'objets et rangs de tableaux séparés par des points.
pub fn at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').filter(|p| !p.is_empty()).try_fold(value, |v, part| match v {
        Value::Array(items) => part.parse::<usize>().ok().and_then(|i| items.get(i)),
        Value::Object(map) => map.get(part),
        _ => None,
    })
}

/// Décode du base64 (standard ou « url », avec ou sans `=`, espaces ignorés).
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err(format!("base64 invalide (caractère « {} »)", c as char)),
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// Un nom de fichier libre dans `dir` : `<capacité>-1.<ext>`, `-2`…
fn free_name(dir: &Path, capability: Capability, ext: &str) -> PathBuf {
    let stem = match capability {
        Capability::GenerateImage => "image",
        Capability::GenerateVoice => "voix",
        Capability::GenerateMusic => "musique",
        Capability::GenerateVideo => "video",
        _ => "genere",
    };
    (1..).map(|n| dir.join(format!("{stem}-{n}.{ext}"))).find(|p| !p.exists()).expect("toujours un nom libre")
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn read_body(mut resp: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    resp.body_mut()
        .with_config()
        .limit(1 << 30)
        .reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("réponse illisible : {e}"))?;
    Ok(bytes)
}

impl Generator for Http {
    fn generate(&self, capability: Capability, prompt: &str, dir: &Path) -> Result<PathBuf, String> {
        let spec = self.spec();
        let template =
            spec.extra.get("request").cloned().unwrap_or_else(|| serde_json::json!({ "prompt": "{prompt}" }));
        let body = fill(&template, prompt);
        let mut req = agent().post(&spec.url).header("Content-Type", "application/json");
        if let Some(headers) = spec.extra.get("headers").and_then(Value::as_object) {
            for (k, v) in headers {
                if let Some(v) = v.as_str() {
                    req = req.header(k.as_str(), v);
                }
            }
        }
        if let Some(header) = &spec.key_header {
            let key = self.key().ok_or_else(|| format!("pas de clé pour {}", spec.label()))?;
            let value = if spec.key_prefix.is_empty() { key } else { format!("{} {key}", spec.key_prefix) };
            req = req.header(header.as_str(), value);
        }
        let resp = req.send(body.to_string().as_bytes()).map_err(|e| format!("{} : {e}", spec.url))?;
        let status = resp.status();
        let bytes = read_body(resp)?;
        if !status.is_success() {
            let text = String::from_utf8_lossy(&bytes);
            let short: String = text.chars().take(300).collect();
            return Err(format!("{} a répondu {status} : {short}", spec.label()));
        }
        let data = match spec.extra.get("response") {
            None | Some(Value::Null) => bytes,
            Some(how) => {
                let doc: Value = serde_json::from_slice(&bytes).map_err(|e| format!("réponse JSON attendue : {e}"))?;
                if let Some(path) = how.get("base64").and_then(Value::as_str) {
                    let text = at_path(&doc, path)
                        .and_then(Value::as_str)
                        .ok_or(format!("rien à « {path} » dans la réponse"))?;
                    base64_decode(text)?
                } else if let Some(path) = how.get("url").and_then(Value::as_str) {
                    let url = at_path(&doc, path)
                        .and_then(Value::as_str)
                        .ok_or(format!("rien à « {path} » dans la réponse"))?;
                    let resp = agent().get(url).call().map_err(|e| format!("{url} : {e}"))?;
                    if !resp.status().is_success() {
                        return Err(format!("{url} a répondu {}", resp.status()));
                    }
                    read_body(resp)?
                } else {
                    return Err("`response` : `base64` ou `url` attendu".into());
                }
            }
        };
        if data.is_empty() {
            return Err(format!("{} n'a rien renvoyé", spec.label()));
        }
        let ext = spec.extra.get("extension").and_then(Value::as_str).unwrap_or(match capability {
            Capability::GenerateImage => "png",
            Capability::GenerateVoice | Capability::GenerateMusic => "mp3",
            _ => "mp4",
        });
        std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
        let path = free_name(dir, capability, ext);
        std::fs::write(&path, data).map_err(|e| format!("{} : {e}", path.display()))?;
        Ok(path)
    }
}
