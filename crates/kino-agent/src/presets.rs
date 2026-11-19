//! Préréglages d'animation (fondu, glissé, apparition qui rebondit, machine à
//! écrire…) et copier/coller d'animations entre clips.
//!
//! Un préréglage = un fichier JSON : les clés de quelques propriétés de clip,
//! placées au début, à la fin ou sur toute la durée du clip, en fraction de la
//! durée du préréglage. Une clé donne sa valeur en absolu (`value`), ou par
//! rapport à la valeur du clip au moment où le préréglage commence : ajoutée
//! (`offset`), multipliée (`factor`), ou décalée d'une part de l'image
//! (`frame_offset`, pour une position). Appliquer un préréglage ne touche pas
//! aux clés de ces propriétés hors de sa plage : un fondu entrant puis un
//! fondu sortant se cumulent. Tout passe par `SetClipAnimation` : une seule
//! étape d'annulation par application.
//!
//! Les intégrés sont dans `presets/` (compilés dans le programme) ; ceux de
//! l'utilisateur dans `%APPDATA%\Kino\presets` (`<nom>.json`).

use kino_core::{Clip, Command, Interp, Keyframe, Param, Point, Project, PropSpec, Sequence, Time, TrackKind, Value};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const BUILTIN: &[(&str, &str)] = &[
    ("fade_in", include_str!("../presets/fade_in.json")),
    ("fade_out", include_str!("../presets/fade_out.json")),
    ("slide_in_left", include_str!("../presets/slide_in_left.json")),
    ("slide_out_right", include_str!("../presets/slide_out_right.json")),
    ("rise_in", include_str!("../presets/rise_in.json")),
    ("pop_in", include_str!("../presets/pop_in.json")),
    ("typewriter", include_str!("../presets/typewriter.json")),
    ("slow_zoom", include_str!("../presets/slow_zoom.json")),
];

/// Où se place un préréglage dans le clip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Au début du clip (une entrée).
    #[default]
    Start,
    /// À la fin du clip (une sortie).
    End,
    /// Sur toute la durée du clip.
    Whole,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetFile {
    label: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    place: Place,
    #[serde(default)]
    duration: Option<f64>,
    keys: BTreeMap<String, Vec<PresetKey>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetKey {
    /// De 0 (début du préréglage) à 1 (sa fin).
    t: f64,
    #[serde(default)]
    value: Option<Value>,
    #[serde(default)]
    offset: Option<Value>,
    #[serde(default)]
    factor: Option<Value>,
    #[serde(default)]
    frame_offset: Option<Point>,
    #[serde(default)]
    interp: Interp,
}

#[derive(Clone, Debug)]
pub struct Preset {
    pub name: String,
    pub label: String,
    pub description: String,
    pub place: Place,
    /// En secondes ; 0 pour `Whole` (la durée du clip).
    pub duration: f64,
    pub builtin: bool,
    keys: BTreeMap<String, Vec<PresetKey>>,
}

impl Preset {
    /// Les propriétés que le préréglage anime.
    pub fn props(&self) -> impl Iterator<Item = &str> {
        self.keys.keys().map(String::as_str)
    }
}

/// Le dossier des préréglages de l'utilisateur.
pub fn user_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kino").join("presets")
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && name.len() <= 64
}

/// Lit et vérifie un préréglage (sans l'appliquer).
fn parse(name: &str, text: &str, builtin: bool) -> Result<Preset, String> {
    if !valid_name(name) {
        return Err(format!("préréglage « {name} » : nom invalide (minuscules, chiffres et _, une lettre d'abord)"));
    }
    let file: PresetFile = serde_json::from_str(text).map_err(|e| format!("préréglage « {name} » : {e}"))?;
    let duration = match (file.place, file.duration) {
        (Place::Whole, _) => 0.0,
        (_, Some(d)) if d.is_finite() && d > 0.0 => d,
        _ => {
            return Err(format!(
                "préréglage « {name} » : `duration` (secondes, positive) requise sauf pour place: whole"
            ))
        }
    };
    if file.keys.is_empty() {
        return Err(format!("préréglage « {name} » : aucune clé"));
    }
    let mut keys = file.keys;
    for (prop, list) in &mut keys {
        let spec =
            PropSpec::find(prop).ok_or_else(|| format!("préréglage « {name} » : propriété `{prop}` inconnue"))?;
        if !spec.animatable() {
            return Err(format!("préréglage « {name} » : `{prop}` ne s'anime pas"));
        }
        if list.is_empty() {
            return Err(format!("préréglage « {name} » : `{prop}` sans clé"));
        }
        for key in list.iter() {
            let given = [key.value.is_some(), key.offset.is_some(), key.factor.is_some(), key.frame_offset.is_some()];
            if given.iter().filter(|g| **g).count() != 1 {
                return Err(format!(
                    "préréglage « {name} », `{prop}` : chaque clé donne une seule de value, offset, factor, frame_offset"
                ));
            }
            if !(0.0..=1.0).contains(&key.t) {
                return Err(format!("préréglage « {name} », `{prop}` : `t` doit être entre 0 et 1"));
            }
        }
        list.sort_by(|a, b| a.t.total_cmp(&b.t));
    }
    Ok(Preset {
        name: name.to_owned(),
        label: file.label,
        description: file.description,
        place: file.place,
        duration,
        builtin,
        keys,
    })
}

/// Les préréglages intégrés.
pub fn builtin() -> Vec<Preset> {
    BUILTIN.iter().map(|(name, text)| parse(name, text, true).expect("préréglage intégré invalide")).collect()
}

/// Les intégrés, puis ceux de `dir` (`<nom>.json`) ; et ce qui n'a pas pu
/// être lu. Un nom déjà pris par un intégré est refusé.
pub fn load(dir: Option<&Path>) -> (Vec<Preset>, Vec<String>) {
    let mut presets = builtin();
    let mut problems = Vec::new();
    let Some(entries) = dir.and_then(|d| std::fs::read_dir(d).ok()) else { return (presets, problems) };
    let mut files: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    for path in files {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        if presets.iter().any(|p| p.builtin && p.name == name) {
            problems
                .push(format!("préréglage « {name} » : nom déjà pris par un préréglage intégré ({})", path.display()));
            continue;
        }
        match std::fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display())) {
            Ok(text) => match parse(&name, &text, false) {
                Ok(preset) => presets.push(preset),
                Err(e) => problems.push(e),
            },
            Err(e) => problems.push(e),
        }
    }
    (presets, problems)
}

/// Pour `list_animation_presets`.
pub fn describe(presets: &[Preset], problems: &[String]) -> serde_json::Value {
    let list: Vec<_> = presets
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "label": p.label,
                "description": p.description,
                "place": p.place,
                "duration": if p.place == Place::Whole { serde_json::Value::Null } else { json!(p.duration) },
                "props": p.props().collect::<Vec<_>>(),
                "builtin": p.builtin,
            })
        })
        .collect();
    json!({ "presets": list, "problems": problems })
}

/// Le clip, sa piste (son type) et sa séquence.
pub fn locate(project: &Project, clip_id: kino_core::Id) -> Option<(&Sequence, TrackKind, &Clip)> {
    project.sequences.iter().find_map(|seq| {
        seq.tracks.iter().find_map(|track| track.clips.iter().find(|c| c.id == clip_id).map(|c| (seq, track.kind, c)))
    })
}

fn add(a: &Value, b: &Value, prop: &str) -> Result<Value, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x + y)),
        (Value::Point(p), Value::Point(q)) => Ok(Value::Point(Point { x: p.x + q.x, y: p.y + q.y })),
        _ => Err(format!("`{prop}` : `offset` doit être du type de la propriété (nombre ou point)")),
    }
}

fn multiply(a: &Value, b: &Value, prop: &str) -> Result<Value, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x * y)),
        (Value::Point(p), Value::Number(k)) => Ok(Value::Point(Point { x: p.x * k, y: p.y * k })),
        (Value::Point(p), Value::Point(q)) => Ok(Value::Point(Point { x: p.x * q.x, y: p.y * q.y })),
        _ => Err(format!("`{prop}` : `factor` multiplie un nombre ou un point")),
    }
}

/// Les commandes qui posent `preset` sur `clip` (une par propriété animée).
/// `frame` : largeur et hauteur de la séquence (pour `frame_offset`).
/// `duration` : en secondes, remplace celle du préréglage (sauf `whole`).
pub fn apply(preset: &Preset, clip: &Clip, frame: (u32, u32), duration: Option<f64>) -> Result<Vec<Command>, String> {
    let clip_secs = clip.duration.as_secs();
    let length = match preset.place {
        Place::Whole => clip_secs,
        _ => match duration {
            Some(d) if d.is_finite() && d > 0.0 => d,
            Some(_) => return Err("`duration` doit être un nombre de secondes positif".into()),
            None => preset.duration,
        }
        .min(clip_secs),
    };
    let start = if preset.place == Place::End { clip_secs - length } else { 0.0 };
    let (from, to) = (Time::from_secs(start), Time::from_secs(start + length));
    let mut commands = Vec::new();
    for (prop, keys) in &preset.keys {
        let current = clip.prop(prop, from).ok_or_else(|| format!("propriété `{prop}` inconnue"))?;
        let mut all: Vec<Keyframe> = match clip.props.get(prop) {
            // Les clés hors de la plage du préréglage restent.
            Some(Param::Animated(existing)) => {
                existing.iter().filter(|k| k.time < from || k.time > to).cloned().collect()
            }
            _ => Vec::new(),
        };
        for key in keys {
            let value = if let Some(v) = &key.value {
                v.clone()
            } else if let Some(v) = &key.offset {
                add(&current, v, prop)?
            } else if let Some(v) = &key.factor {
                multiply(&current, v, prop)?
            } else if let Some(p) = key.frame_offset {
                let shift = Point { x: p.x * frame.0 as f64, y: p.y * frame.1 as f64 };
                add(&current, &Value::Point(shift), prop)
                    .map_err(|_| format!("`{prop}` : `frame_offset` va sur un point"))?
            } else {
                unreachable!("vérifié à la lecture")
            };
            all.push(Keyframe { time: Time::from_secs(start + key.t * length), value, interp: key.interp });
        }
        commands.push(Command::SetClipAnimation { clip_id: clip.id, prop: prop.clone(), keys: all });
    }
    Ok(commands)
}

/// Les commandes qui recopient les animations de `from` sur `to` (de type de
/// piste `kind`), aux mêmes instants depuis le début du clip. `props` : les
/// propriétés à prendre (toutes celles qui sont animées si `None`). Les clés
/// au-delà de la fin de `to` sont laissées ; une propriété qui ne va pas sur
/// `to` (le texte d'un titre vers une vidéo) est sautée.
pub fn paste(from: &Clip, to: &Clip, kind: TrackKind, props: Option<&[String]>) -> Vec<Command> {
    let mut commands = Vec::new();
    for (name, param) in &from.props {
        let Param::Animated(keys) = param else { continue };
        if props.is_some_and(|wanted| !wanted.iter().any(|p| p == name)) {
            continue;
        }
        if !PropSpec::find(name).is_some_and(|spec| spec.applies(kind, to.source)) {
            continue;
        }
        let keys: Vec<Keyframe> = keys.iter().filter(|k| k.time <= to.duration).cloned().collect();
        if !keys.is_empty() {
            commands.push(Command::SetClipAnimation { clip_id: to.id, prop: name.clone(), keys });
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_presets_are_valid() {
        let presets = builtin();
        assert_eq!(presets.len(), BUILTIN.len());
        assert!(presets.iter().all(|p| !p.label.is_empty() && !p.description.is_empty()));
    }

    #[test]
    fn a_bad_preset_says_why() {
        let bad = |text: &str| parse("essai", text, false).unwrap_err();
        assert!(bad("{").contains("essai"));
        assert!(bad(r#"{"label": "x", "keys": {}}"#).contains("duration"));
        assert!(bad(r#"{"label": "x", "duration": 1, "keys": {}}"#).contains("aucune clé"));
        assert!(
            bad(r#"{"label": "x", "duration": 1, "keys": {"taille": [{"t": 0, "value": 1}]}}"#).contains("inconnue")
        );
        assert!(
            bad(r#"{"label": "x", "duration": 1, "keys": {"text": [{"t": 0, "value": "a"}]}}"#).contains("ne s'anime")
        );
        assert!(bad(r#"{"label": "x", "duration": 1, "keys": {"opacity": [{"t": 0}]}}"#).contains("une seule"));
        assert!(bad(r#"{"label": "x", "duration": 1, "keys": {"opacity": [{"t": 2, "value": 1}]}}"#)
            .contains("entre 0 et 1"));
        assert!(parse("Mauvais-Nom", r#"{"label": "x", "place": "whole", "keys": {}}"#, false)
            .unwrap_err()
            .contains("nom"));
    }
}
