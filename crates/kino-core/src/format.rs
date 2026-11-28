//! Format de fichier `.kino` : version et migrations.
//!
//! Un projet enregistré ne doit jamais devenir illisible. Chaque changement
//! de format augmente `FORMAT_VERSION` et ajoute une fonction `vN_to_vM` qui
//! transforme le JSON de l'ancienne version ; à l'ouverture on les enchaîne.
//! Les fichiers de `tests/projets/` vérifient que chaque ancienne version
//! s'ouvre toujours.

use crate::model::Project;
use serde_json::{json, Value};
use std::fmt;

/// Version écrite par ce programme.
/// - 1 : v0.1 (pas de champ `format_version`), un seul jeu de pistes.
/// - 2 : plusieurs séquences ; la source d'un clip est `source` (média, séquence ou
///   générateur) au lieu de `media_id`.
/// - 3 : masques des clips (`masks`), tracés (`Value::Path`), propriété `matte`.
///   Rien ne change dans ce qui existait : la migration ne fait que monter le numéro.
/// - 4 : transcription d'un média (`transcript`). Même chose : seul le numéro monte.
/// - 5 : séquences d'image fixe (`still`, documents photo). Seul le numéro monte.
pub const FORMAT_VERSION: u32 = 5;

#[derive(Debug)]
pub struct LoadError(pub String);

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadError {}

impl Project {
    /// Lit un projet, quelle que soit la version qui l'a écrit.
    pub fn from_json(text: &str) -> Result<Project, LoadError> {
        let mut doc: Value = serde_json::from_str(text).map_err(|e| LoadError(format!("JSON invalide : {e}")))?;
        // Les fichiers v0.1 n'ont pas de numéro de version.
        let version = match doc.get("format_version") {
            None => 1,
            Some(v) => v.as_u64().ok_or_else(|| LoadError("`format_version` invalide".into()))?,
        };
        if version > FORMAT_VERSION as u64 {
            return Err(LoadError(format!(
                "ce projet a été enregistré par une version plus récente de Kino (format {version}, ce programme lit jusqu'au format {FORMAT_VERSION})"
            )));
        }
        if version < 2 {
            doc = v1_to_v2(doc)?;
        }
        if version < 5 {
            doc["format_version"] = json!(5);
        }
        clip_sources(&mut doc);
        let project: Project = serde_json::from_value(doc).map_err(|e| LoadError(format!("projet illisible : {e}")))?;
        if project.sequences.is_empty() {
            return Err(LoadError("projet sans séquence".into()));
        }
        Ok(project)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("un projet se sérialise toujours")
    }
}

/// Le format 2 a d'abord gardé `media_id` sur les clips (comme la v1), avant
/// que la source d'un clip puisse être autre chose qu'un média. On accepte les
/// deux écritures : `"media_id": 3` devient `"source": {"media": 3}`.
fn clip_sources(doc: &mut Value) {
    // Sort un tableau de son parent, le temps de le corriger (pas d'emprunts imbriqués).
    let take = |v: &mut Value, key: &str| v.get_mut(key).and_then(Value::as_array_mut).map(std::mem::take);
    let Some(mut sequences) = take(doc, "sequences") else { return };
    for seq in &mut sequences {
        let Some(mut tracks) = take(seq, "tracks") else { continue };
        for track in &mut tracks {
            let Some(mut clips) = take(track, "clips") else { continue };
            for clip in clips.iter_mut().filter_map(Value::as_object_mut) {
                if !clip.contains_key("source") {
                    if let Some(id) = clip.remove("media_id") {
                        clip.insert("source".into(), json!({ "media": id }));
                    }
                }
            }
            track["clips"] = Value::Array(clips);
        }
        seq["tracks"] = Value::Array(tracks);
    }
    doc["sequences"] = Value::Array(sequences);
}

/// v1 → v2 : les pistes et les réglages du projet deviennent sa première séquence.
fn v1_to_v2(mut doc: Value) -> Result<Value, LoadError> {
    let obj = doc.as_object_mut().ok_or_else(|| LoadError("un projet doit être un objet JSON".into()))?;
    let settings = obj.remove("settings").ok_or_else(|| LoadError("projet v1 sans `settings`".into()))?;
    let tracks = obj.remove("tracks").unwrap_or_else(|| json!([]));
    let next_id = obj.get("next_id").and_then(Value::as_u64).ok_or_else(|| LoadError("`next_id` manquant".into()))?;
    obj.insert(
        "sequences".into(),
        json!([{ "id": next_id, "name": "Séquence 1", "settings": settings, "tracks": tracks }]),
    );
    obj.insert("next_id".into(), json!(next_id + 1));
    obj.insert("format_version".into(), json!(2));
    Ok(doc)
}
