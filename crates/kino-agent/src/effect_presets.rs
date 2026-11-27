//! Préréglages d'effets : la pile d'effets d'un clip (noms, réglages, images
//! clés) enregistrée sous un nom, puis réappliquée sur d'autres clips du même
//! type de piste. Un préréglage = un fichier `<nom>.json` dans
//! `%APPDATA%\Kino\effect_presets` ; on peut l'écrire, le copier, le partager.
//!
//! Appliquer passe par les commandes ordinaires (`RemoveEffect` si l'on remplace,
//! puis `AddEffect`, `SetKeyframe`) en un seul lot : un seul Ctrl+Z. Les images
//! clés sont relatives au début du clip ; celles qui tombent après la fin d'un
//! clip plus court sont laissées de côté.

use kino_core::{Clip, Command, Param, Project, TrackKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Un effet de la pile, tel qu'enregistré.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetEffect {
    pub kind: String,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
}

/// Le fichier d'un préréglage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectPreset {
    /// Nom affiché.
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// Type de piste des clips qui le reçoivent : vidéo ou audio.
    pub track: TrackKind,
    pub effects: Vec<PresetEffect>,
}

/// Un préréglage chargé, avec son nom (celui du fichier).
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub name: String,
    pub preset: EffectPreset,
}

/// `%APPDATA%\Kino\effect_presets`.
pub fn user_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Kino")
        .join("effect_presets")
}

fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Les préréglages du dossier (par nom), et les fichiers illisibles.
pub fn load(dir: Option<&Path>) -> (Vec<Named>, Vec<String>) {
    let (mut list, mut problems) = (Vec::new(), Vec::new());
    let Some(dir) = dir else { return (list, problems) };
    let Ok(entries) = std::fs::read_dir(dir) else { return (list, problems) };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        match read.and_then(|text| serde_json::from_str::<EffectPreset>(&text).map_err(|e| e.to_string())) {
            Ok(preset) => list.push(Named { name, preset }),
            Err(e) => problems.push(format!("préréglage d'effets {} : {e}", path.display())),
        }
    }
    (list, problems)
}

/// Le type de la piste qui porte le clip `id`, et le clip.
fn locate(project: &Project, id: kino_core::Id) -> Result<(TrackKind, &Clip), String> {
    for track in project.sequences.iter().flat_map(|s| &s.tracks) {
        if let Some(clip) = track.clips.iter().find(|c| c.id == id) {
            return Ok((track.kind, clip));
        }
    }
    Err(format!("clip {id} introuvable"))
}

/// Enregistre les effets du clip sous `name` (remplace un préréglage du même nom).
pub fn save(
    dir: &Path,
    project: &Project,
    clip_id: kino_core::Id,
    name: &str,
    label: Option<&str>,
    description: &str,
) -> Result<(PathBuf, EffectPreset), String> {
    if !is_name(name) {
        return Err(format!("« {name} » : nom en minuscules, chiffres et _, en commençant par une lettre"));
    }
    let (track, clip) = locate(project, clip_id)?;
    if clip.effects.is_empty() {
        return Err(format!("le clip {clip_id} n'a aucun effet à enregistrer"));
    }
    let preset = EffectPreset {
        label: label.map(str::to_owned).unwrap_or_else(|| name.replace('_', " ")),
        description: description.to_owned(),
        track,
        effects: clip.effects.iter().map(|e| PresetEffect { kind: e.kind.clone(), params: e.params.clone() }).collect(),
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let path = dir.join(format!("{name}.json"));
    let text = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{} : {e}", path.display()))?;
    Ok((path, preset))
}

/// Les commandes qui posent le préréglage sur les clips (après avoir retiré
/// leurs effets avec `replace`). Refuse un clip de l'autre type de piste.
pub fn commands(
    project: &Project,
    preset: &Named,
    clip_ids: &[kino_core::Id],
    replace: bool,
) -> Result<Vec<Command>, String> {
    let mut out = Vec::new();
    for &id in clip_ids {
        let (track, clip) = locate(project, id)?;
        if track != preset.preset.track {
            let want = if preset.preset.track == TrackKind::Video { "vidéo" } else { "audio" };
            return Err(format!(
                "« {} » va sur un clip d'une piste {want} ; le clip {id} n'en est pas un",
                preset.name
            ));
        }
        if replace {
            out.extend(clip.effects.iter().map(|e| Command::RemoveEffect { effect_id: e.id }));
        }
        for effect in &preset.preset.effects {
            let fixed = effect
                .params
                .iter()
                .filter_map(|(k, p)| match p {
                    Param::Static(v) => Some((k.clone(), v.clone())),
                    Param::Animated(_) => None,
                })
                .collect();
            out.push(Command::AddEffect { clip_id: id, kind: effect.kind.clone(), params: fixed });
            let keys = effect.params.iter().filter_map(|(k, p)| match p {
                Param::Animated(keys) => Some((k, keys)),
                Param::Static(_) => None,
            });
            for (param, keys) in keys {
                for key in keys.iter().filter(|key| key.time <= clip.duration) {
                    out.push(Command::SetKeyframe {
                        effect_id: PENDING,
                        param: param.clone(),
                        time: key.time,
                        value: key.value.clone(),
                        interp: key.interp,
                    });
                }
            }
        }
    }
    Ok(out)
}

/// Les `SetKeyframe` d'un effet que le lot vient de créer ne connaissent pas
/// encore son identifiant : on le marque ici, et [`resolve`] le remplace.
pub const PENDING: kino_core::Id = 0;

/// Applique les commandes une par une sur `apply` (qui renvoie les identifiants
/// créés) en reliant chaque `SetKeyframe` à l'effet ajouté juste avant.
/// Sert à préparer le lot : on simule sur une copie pour connaître les identifiants.
pub fn resolve(project: &Project, commands: Vec<Command>) -> Result<Vec<Command>, String> {
    let mut sim = kino_core::Editor::new(project.clone());
    let mut last = PENDING;
    let mut out = Vec::with_capacity(commands.len());
    for mut cmd in commands {
        if let Command::SetKeyframe { effect_id, .. } = &mut cmd {
            if *effect_id == PENDING {
                *effect_id = last;
            }
        }
        let created = sim.apply(cmd.clone()).map_err(|e| e.to_string())?;
        if matches!(cmd, Command::AddEffect { .. }) {
            last = created[0];
        }
        out.push(cmd);
    }
    Ok(out)
}

/// Pour `list_effect_presets`.
pub fn describe(list: &[Named], problems: &[String]) -> serde_json::Value {
    let presets: Vec<_> = list
        .iter()
        .map(|n| {
            serde_json::json!({
                "name": n.name,
                "label": n.preset.label,
                "description": n.preset.description,
                "track": n.preset.track,
                "effects": n.preset.effects.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::json!({ "presets": presets, "problems": problems })
}
