//! Les effets vus par les agents : la liste tirée des manifestes, et la
//! vérification des commandes qui en parlent. Le cœur ne connaît pas les
//! manifestes (il ne dépend que de serde) : c'est ici qu'on refuse un nom
//! d'effet inconnu ou un paramètre hors bornes, avant de toucher au projet.

use kino_core::{Command, Id, Project, TrackKind, Value as KValue};
use kino_render::{EffectKind, EffectParam, EffectRegistry, ParamKind};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Les effets et transitions disponibles, pour `list_effects`.
pub fn describe(registry: &EffectRegistry, problems: &[String]) -> Value {
    let effects: Vec<Value> = registry
        .iter()
        .map(|e| {
            json!({
                "name": e.name,
                "kind": kind_name(e.kind),
                "label": e.label,
                "description": e.description,
                "params": e.params.iter().map(param).collect::<Vec<_>>(),
                "builtin": e.origin.is_none(),
            })
        })
        .collect();
    json!({ "effects": effects, "problems": problems })
}

fn kind_name(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Effect => "effect",
        EffectKind::Transition => "transition",
        EffectKind::Audio => "audio",
    }
}

fn param(p: &EffectParam) -> Value {
    let kind = match p.kind {
        ParamKind::Number => "number",
        ParamKind::Point => "point",
        ParamKind::Color => "color",
        ParamKind::Bool => "bool",
        ParamKind::Choice => "choice",
        ParamKind::Lut => "lut",
    };
    let mut v = json!({ "name": p.name, "type": kind, "default": p.default, "description": p.description });
    let map = v.as_object_mut().expect("objet");
    if let Some(min) = p.min {
        map.insert("min".into(), json!(min));
    }
    if let Some(max) = p.max {
        map.insert("max".into(), json!(max));
    }
    if !p.options.is_empty() {
        map.insert("options".into(), json!(p.options));
    }
    if p.pixels {
        map.insert("pixels".into(), json!(true));
    }
    v
}

/// Type de la piste qui porte ce clip.
fn track_kind(project: &Project, clip_id: Id) -> Option<TrackKind> {
    project.sequences.iter().flat_map(|s| &s.tracks).find(|t| t.clips.iter().any(|c| c.id == clip_id)).map(|t| t.kind)
}

/// Le nom d'effet (ou de transition) existe et chaque valeur convient à son
/// manifeste. Sur une piste vidéo : un effet ou une transition vidéo ; sur une
/// piste audio : un effet audio (les transitions audio sont toutes des fondus
/// enchaînés, leur nom n'est pas vérifié). Une commande qui vise un effet créé
/// plus tôt dans le même lot passe : il n'existe pas encore.
pub fn check(cmd: &Command, project: &Project, registry: &EffectRegistry) -> Result<(), String> {
    let lookup = |name: &str, want: EffectKind| {
        let names = || {
            let list: Vec<_> = registry.iter().filter(|e| e.kind == want).map(|e| e.name.as_str()).collect();
            list.join(", ")
        };
        let what = match want {
            EffectKind::Effect => "effets vidéo",
            EffectKind::Transition => "transitions",
            EffectKind::Audio => "effets audio",
        };
        match registry.get(name) {
            Some(spec) if spec.kind == want => Ok(spec),
            Some(spec) => {
                let (is, tool) = match spec.kind {
                    EffectKind::Transition => ("une transition", "add_transition"),
                    EffectKind::Audio => ("un effet audio, pour un clip d'une piste audio", "add_effect"),
                    EffectKind::Effect => ("un effet vidéo, pour un clip d'une piste vidéo", "add_effect"),
                };
                Err(format!("« {name} » est {is} ({tool}) ; {what} : {}", names()))
            }
            None => Err(format!("« {name} » inconnu ; {what} : {} (voir list_effects)", names())),
        }
    };
    let check_all = |spec: &kino_render::EffectSpec, params: &BTreeMap<String, KValue>| {
        params.iter().try_for_each(|(name, value)| spec.check(name, value))
    };
    match cmd {
        Command::AddEffect { clip_id, kind, params } => match track_kind(project, *clip_id) {
            Some(TrackKind::Video) => check_all(lookup(kind, EffectKind::Effect)?, params),
            Some(TrackKind::Audio) => check_all(lookup(kind, EffectKind::Audio)?, params),
            None => Ok(()),
        },
        Command::AddTransition { clip_id, kind, params, .. }
            if track_kind(project, *clip_id) == Some(TrackKind::Video) =>
        {
            check_all(lookup(kind, EffectKind::Transition)?, params)
        }
        Command::SetParam { effect_id, name, value } | Command::SetKeyframe { effect_id, param: name, value, .. } => {
            // Un effet chargé d'un projet mais absent du registre (dossier
            // d'effets manquant) reste modifiable : on ne peut rien vérifier.
            match project.effect(*effect_id).and_then(|e| registry.get(&e.kind)) {
                Some(spec) => spec.check(name, value),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// `%APPDATA%\Kino\effects` : les effets écrits par les agents (ou à la main),
/// chargés par l'application et par `kino-mcp` en plus des intégrés.
pub fn user_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kino").join("effects")
}

/// Ce que `create_effect` a écrit.
pub struct Created {
    pub spec: kino_render::EffectSpec,
    pub folder: PathBuf,
    pub replaced: bool,
}

/// Vérifie l'effet (comme au chargement : manifeste, shader compilé par naga),
/// puis l'écrit dans `user_dir/<name>/`. Un effet intégré, ou venu d'un autre
/// dossier, n'est jamais remplacé ; un effet du dossier utilisateur l'est
/// (l'agent corrige le sien). Rien n'est écrit si quoi que ce soit cloche.
pub fn create(registry: &EffectRegistry, user_dir: &Path, args: &Value) -> Result<Created, String> {
    let name = args.get("name").and_then(Value::as_str).ok_or("`name` requis")?;
    let manifest = match args.get("manifest") {
        Some(Value::String(text)) => text.clone(),
        Some(object @ Value::Object(_)) => serde_json::to_string_pretty(object).map_err(|e| e.to_string())?,
        _ => return Err("`manifest` requis : l'objet effect.json (label, description, params…)".into()),
    };
    let shader = args.get("shader").and_then(Value::as_str).ok_or("`shader` requis : le code WGSL de `main`")?;
    let folder = user_dir.join(name);
    let replaced = match registry.get(name) {
        None => false,
        Some(existing) => match &existing.origin {
            None => return Err(format!("« {name} » est un effet intégré de Kino : choisis un autre nom")),
            Some(origin) if !same_dir(origin, &folder) => {
                return Err(format!("« {name} » existe déjà dans {} : choisis un autre nom", origin.display()));
            }
            Some(_) => true,
        },
    };
    let spec = EffectRegistry::validate(name, &manifest, shader)?;

    // Écrit à côté puis renommé : jamais d'effet à moitié écrit dans le dossier.
    std::fs::create_dir_all(user_dir).map_err(|e| format!("{} : {e}", user_dir.display()))?;
    let partial = user_dir.join(format!(".{name}.partiel"));
    let _ = std::fs::remove_dir_all(&partial);
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(&partial)?;
        std::fs::write(partial.join("effect.json"), &manifest)?;
        std::fs::write(partial.join("shader.wgsl"), shader)?;
        if folder.exists() {
            std::fs::remove_dir_all(&folder)?;
        }
        std::fs::rename(&partial, &folder)
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(format!("écriture de {} impossible : {e}", folder.display()));
    }
    Ok(Created { spec, folder, replaced })
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// La réponse de `create_effect`.
pub fn created(created: &Created, problems: &[String]) -> Value {
    let spec = &created.spec;
    json!({
        "name": spec.name,
        "kind": kind_name(spec.kind),
        "label": spec.label,
        "params": spec.params.iter().map(param).collect::<Vec<_>>(),
        "folder": created.folder.display().to_string(),
        "replaced": created.replaced,
        "problems": problems,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kino_core::{Editor, Generator, Time};

    fn setup() -> (Editor, Id, Id) {
        let mut ed = Editor::new(Project::new("t"));
        let video = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
        let audio = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
        let clip = ed
            .apply(Command::AddClip {
                track_id: video,
                media_id: None,
                source_sequence_id: None,
                generator: Some(Generator::Solid),
                start: Time::ZERO,
                source_in: None,
                duration: Some(Time::from_secs(2.0)),
                audio_track_id: None,
            })
            .unwrap()[0];
        (ed, clip, audio)
    }

    fn add_effect(clip_id: Id, kind: &str, params: &[(&str, KValue)]) -> Command {
        let params = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        Command::AddEffect { clip_id, kind: kind.into(), params }
    }

    #[test]
    fn effect_names_and_values_follow_the_manifests() {
        let (registry, problems) = EffectRegistry::builtin();
        assert!(problems.is_empty());
        let (mut ed, clip, _) = setup();
        let p = ed.project().clone();
        assert!(check(&add_effect(clip, "gaussian_blur", &[("radius", KValue::Number(4.0))]), &p, &registry).is_ok());
        let e = check(&add_effect(clip, "flou", &[]), &p, &registry).unwrap_err();
        assert!(e.contains("inconnu") && e.contains("gaussian_blur"), "{e}");
        let e = check(&add_effect(clip, "cross_dissolve", &[]), &p, &registry).unwrap_err();
        assert!(e.contains("add_transition"), "{e}");
        let e =
            check(&add_effect(clip, "gaussian_blur", &[("radius", KValue::Number(900.0))]), &p, &registry).unwrap_err();
        assert!(e.contains("entre 0 et 250"), "{e}");
        let e =
            check(&add_effect(clip, "gaussian_blur", &[("rayon", KValue::Number(1.0))]), &p, &registry).unwrap_err();
        assert!(e.contains("radius"), "{e}");

        // Sur un effet existant : set_param et set_keyframe vérifiés aussi.
        let effect = ed.apply(add_effect(clip, "gaussian_blur", &[])).unwrap()[0];
        let p = ed.project().clone();
        let set =
            |value: f64| Command::SetParam { effect_id: effect, name: "radius".into(), value: KValue::Number(value) };
        assert!(check(&set(20.0), &p, &registry).is_ok());
        assert!(check(&set(-1.0), &p, &registry).is_err());
        let key = Command::SetKeyframe {
            effect_id: effect,
            param: "radius".into(),
            time: Time::ZERO,
            value: KValue::Text("fort".into()),
            interp: Default::default(),
        };
        assert!(check(&key, &p, &registry).unwrap_err().contains("attend un nombre"));
    }

    #[test]
    fn a_clip_of_an_audio_track_takes_audio_effects_only() {
        let (registry, _) = EffectRegistry::builtin();
        let (mut ed, video_clip, audio) = setup();
        let media = ed
            .apply(Command::ImportMedia {
                path: "voix.wav".into(),
                kind: kino_core::MediaKind::Audio,
                duration: Some(Time::from_secs(2.0)),
                width: None,
                height: None,
                fps: None,
                has_audio: Some(true),
            })
            .unwrap()[0];
        let clip = ed
            .apply(Command::AddClip {
                track_id: audio,
                media_id: Some(media),
                source_sequence_id: None,
                generator: None,
                start: Time::ZERO,
                source_in: None,
                duration: Some(Time::from_secs(2.0)),
                audio_track_id: None,
            })
            .unwrap()[0];
        let p = ed.project().clone();
        assert!(check(&add_effect(clip, "compressor", &[("ratio", KValue::Number(8.0))]), &p, &registry).is_ok());
        let e = check(&add_effect(clip, "compressor", &[("ratio", KValue::Number(80.0))]), &p, &registry).unwrap_err();
        assert!(e.contains("entre 1 et 20"), "{e}");
        let e = check(&add_effect(clip, "gaussian_blur", &[]), &p, &registry).unwrap_err();
        assert!(e.contains("piste vidéo") && e.contains("equalizer"), "{e}");
        let e = check(&add_effect(video_clip, "gain", &[]), &p, &registry).unwrap_err();
        assert!(e.contains("piste audio") && e.contains("vignette"), "{e}");
        let e = check(&add_effect(clip, "reverb", &[]), &p, &registry).unwrap_err();
        assert!(e.contains("inconnu") && e.contains("denoise") && !e.contains("vignette"), "{e}");
        // Ses paramètres aussi, une fois posé.
        let effect = ed.apply(add_effect(clip, "fade", &[])).unwrap()[0];
        let p = ed.project().clone();
        let set = |name: &str, value: KValue| Command::SetParam { effect_id: effect, name: name.into(), value };
        assert!(check(&set("curve", KValue::Text("linear".into())), &p, &registry).is_ok());
        assert!(check(&set("curve", KValue::Text("carrée".into())), &p, &registry).unwrap_err().contains("smooth"));
        assert!(check(&set("fade_in", KValue::Number(-1.0)), &p, &registry).is_err());
    }

    #[test]
    fn transitions_are_checked_on_video_tracks_only() {
        let (registry, _) = EffectRegistry::builtin();
        let (ed, clip, _) = setup();
        let p = ed.project();
        let transition = |clip_id, kind: &str| Command::AddTransition {
            clip_id,
            kind: kind.into(),
            duration: Time::from_secs(1.0),
            align: Default::default(),
            params: Default::default(),
        };
        assert!(check(&transition(clip, "dip_to_black"), p, &registry).is_ok());
        let e = check(&transition(clip, "tourbillon"), p, &registry).unwrap_err();
        assert!(e.contains("cross_dissolve") && !e.contains("gaussian_blur"), "{e}");
        assert!(check(&transition(clip, "vignette"), p, &registry).unwrap_err().contains("add_effect"));
        // Clip inconnu : le cœur jugera.
        assert!(check(&transition(999, "crossfade"), p, &registry).is_ok());
    }

    #[test]
    fn the_list_shows_types_and_bounds() {
        let (registry, _) = EffectRegistry::builtin();
        let list = describe(&registry, &["un souci".into()]);
        let blur = list["effects"].as_array().unwrap().iter().find(|e| e["name"] == "gaussian_blur").unwrap();
        assert_eq!(blur["kind"], "effect");
        assert_eq!(blur["params"][0]["name"], "radius");
        assert_eq!((blur["params"][0]["min"].as_f64(), blur["params"][0]["max"].as_f64()), (Some(0.0), Some(250.0)));
        assert_eq!(blur["params"][0]["pixels"], true);
        assert_eq!(list["problems"][0], "un souci");
        let eq = list["effects"].as_array().unwrap().iter().find(|e| e["name"] == "equalizer").unwrap();
        assert_eq!(eq["kind"], "audio");
        assert!(eq["params"].as_array().unwrap().iter().any(|p| p["name"] == "mid_q" && p["max"] == 10.0));
    }
}
