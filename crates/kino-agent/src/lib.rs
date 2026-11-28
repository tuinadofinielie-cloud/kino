//! Le serveur MCP de Kino, en bibliothèque.
//!
//! Il expose les commandes de `kino-core` comme des outils : n'importe quel
//! agent compatible MCP (Claude Code, Codex, Gemini CLI...) peut donc monter
//! un projet. Le nom d'un outil est le `type` de la commande correspondante.
//!
//! Le protocole (JSON-RPC, une ligne par message) est le même partout ; ce qui
//! change, c'est où vit le projet : un [`Backend`]. [`FileBackend`] travaille
//! sur un fichier (le binaire `kino-mcp` seul) ; l'application fournit le sien,
//! qui passe par la session du projet ouvert.

use kino_core::{Command, History, Id, MediaKind, Project, Step, Time};
use kino_render::{EffectRegistry, Gpu, MediaFrames};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod background;
pub mod effect_presets;
pub mod effects;
mod file;
pub mod local;
pub mod presets;
pub mod silences;
pub mod skills;
pub mod tools;
pub mod transcription;
pub mod view;

pub use file::FileBackend;
pub use kino_ai;

/// Les fournisseurs d'IA de la machine : `%APPDATA%\Kino\ai.json` et le trousseau du système. Renvoie aussi les
/// problèmes à signaler (réglages illisibles, clé écrite dans le fichier).
pub fn system_ai() -> (kino_ai::Ai, Vec<String>) {
    let mut problems = Vec::new();
    let secrets: Arc<dyn kino_ai::SecretStore> = match kino_ai::SystemStore::new() {
        Ok(store) => Arc::new(store),
        Err(e) => {
            problems.push(e);
            Arc::new(kino_ai::MemoryStore::default())
        }
    };
    let (ai, more) = kino_ai::Ai::load(&kino_ai::default_config_path(), secrets);
    problems.extend(more);
    (ai, problems)
}

/// D'où le serveur tire les fournisseurs d'IA : relus à chaque appel, pour suivre les réglages changés pendant
/// la connexion.
pub type AiSource = Box<dyn Fn() -> kino_ai::Ai + Send>;

const INSTRUCTIONS: &str = "Kino est un logiciel de montage vidéo. Appelle `get_project` pour voir l'état \
(séquences, pistes, clips, identifiants) avant de modifier. Un projet contient une ou plusieurs \
séquences (des timelines) ; la première est la séquence principale. Tous les temps sont en secondes et alignés sur la grille \
d'images. Pour plusieurs modifications liées, utilise `batch` (tout ou rien, un seul undo). \
`list_skills` donne les guides .md (ceux du projet, puis ceux de l'utilisateur) : lis ceux qui concernent la tâche avant de monter. \
`list_effects` donne les effets et transitions avec leurs paramètres ; `render_frame` écrit une image \
PNG de la séquence à un instant, pour vérifier le résultat ; `contact_sheet` en met plusieurs sur une planche, et \
`timeline_summary` résume la timeline en quelques lignes. `export` écrit le fichier final (vidéo, son ou \
images) selon un préréglage de `list_export_presets`.";

/// Réponse des outils qui ont besoin de l'interface, en mode autonome.
pub const ONLY_APP: &str = "seulement dans l'application Kino : ici, kino-mcp travaille seul sur un fichier, \
sans tête de lecture ni sélection";

/// Où vit le projet que les outils lisent et modifient.
pub trait Backend {
    /// Le projet tel qu'il est maintenant.
    fn project(&self) -> Arc<Project>;
    /// Applique les commandes (tout ou rien, une seule étape d'annulation),
    /// au nom de `author` ; renvoie les identifiants créés.
    fn apply(&mut self, commands: Vec<Command>, author: &str) -> Result<Vec<Id>, String>;
    fn undo(&mut self) -> Result<(), String>;
    fn redo(&mut self) -> Result<(), String>;
    fn can_undo(&self) -> bool;
    fn can_redo(&self) -> bool;
    /// Les étapes faites et annulées, avec leurs auteurs.
    fn history(&self) -> History;
    /// Le registre des effets, et ce qui n'a pas pu y entrer.
    fn effects(&self) -> (Arc<EffectRegistry>, Vec<String>);
    /// Le dossier où `create_effect` écrit (`None` : outil indisponible).
    fn user_effects_dir(&self) -> Option<PathBuf>;
    /// Relit les effets sur le disque et met le nouveau registre en service ;
    /// renvoie ce qui n'a pas pu y entrer.
    fn reload_effects(&mut self) -> Vec<String>;
    /// Dossiers des skills, du plus prioritaire au moins prioritaire.
    fn skill_dirs(&self) -> Vec<skills::Dir>;
    /// La carte graphique (ouverte au premier rendu si besoin).
    fn gpu(&mut self) -> Result<Arc<Gpu>, String>;
    /// Une phrase pour l'agent : où il travaille (fichier, application).
    fn describe(&self) -> String;

    /// Où ranger les fichiers générés (images, voix…) : à côté du projet s'il est enregistré.
    fn generated_dir(&self) -> PathBuf {
        std::env::temp_dir().join("kino-genere")
    }

    // L'état de l'interface : seulement dans l'application. Le serveur vérifie
    // les valeurs (instant aligné et dans la séquence principale, clips qui
    // existent) avant de les passer.

    /// La tête de lecture (sur la séquence principale), et si la lecture tourne.
    fn playhead(&self) -> Result<(Time, bool), String> {
        Err(ONLY_APP.into())
    }
    fn set_playhead(&mut self, _at: Time) -> Result<(), String> {
        Err(ONLY_APP.into())
    }
    /// Les clips choisis dans la timeline.
    fn selection(&self) -> Result<Vec<Id>, String> {
        Err(ONLY_APP.into())
    }
    fn select(&mut self, _clips: Vec<Id>) -> Result<(), String> {
        Err(ONLY_APP.into())
    }
}

/// Un client MCP : le protocole, au-dessus d'un [`Backend`].
pub struct Server<B: Backend> {
    backend: B,
    /// Nom du client (`clientInfo.name` à l'initialisation) : l'auteur de ses modifications.
    author: String,
    frames: MediaFrames,
    /// Les préréglages d'animation de l'utilisateur (en plus des intégrés).
    presets_dir: Option<PathBuf>,
    /// Les préréglages d'effets (`%APPDATA%\Kino\effect_presets`).
    effect_presets_dir: Option<PathBuf>,
    /// Les fournisseurs d'IA (par défaut : aucun réglage, clés en mémoire).
    ai: AiSource,
}

impl<B: Backend> Server<B> {
    pub fn new(backend: B) -> Server<B> {
        Server {
            backend,
            author: "agent".into(),
            frames: MediaFrames::new(512 << 20),
            presets_dir: None,
            effect_presets_dir: None,
            ai: Box::new(kino_ai::Ai::default),
        }
    }

    /// Ces fournisseurs d'IA (les faux, dans les tests).
    pub fn with_ai(mut self, ai: kino_ai::Ai) -> Server<B> {
        self.ai = Box::new(move || ai.clone());
        self
    }

    /// Les fournisseurs d'IA relus à chaque appel (`system_ai` dans l'application et `kino-mcp`).
    pub fn with_ai_source(mut self, source: AiSource) -> Server<B> {
        self.ai = source;
        self
    }

    /// Les fournisseurs d'IA tels qu'ils sont maintenant.
    pub fn ai(&self) -> kino_ai::Ai {
        (self.ai)()
    }

    /// Lit aussi les préréglages d'animation de `dir` (`%APPDATA%\Kino\presets`).
    pub fn with_presets_dir(mut self, dir: PathBuf) -> Server<B> {
        self.presets_dir = Some(dir);
        self
    }

    /// Lit et écrit les préréglages d'effets dans `dir`.
    pub fn with_effect_presets_dir(mut self, dir: PathBuf) -> Server<B> {
        self.effect_presets_dir = Some(dir);
        self
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    /// Sert une connexion : une requête par ligne, une réponse par ligne.
    /// S'arrête à la fin de l'entrée ou quand la sortie est fermée.
    pub fn serve(&mut self, input: impl BufRead, mut output: impl Write) {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let response = match serde_json::from_str::<Value>(&line) {
                Ok(msg) => self.handle(&msg),
                Err(e) => Some(rpc_error(Value::Null, -32700, &format!("JSON invalide : {e}"))),
            };
            if let Some(response) = response {
                // Une seule écriture par message : écrit morceau par morceau sur une
                // socket, un long JSON partait en dizaines de petits paquets (19 ms).
                let mut text = response.to_string();
                text.push('\n');
                if output.write_all(text.as_bytes()).and_then(|_| output.flush()).is_err() {
                    break;
                }
            }
        }
    }

    /// Un message JSON-RPC ; `None` pour une notification (jamais de réponse).
    pub fn handle(&mut self, msg: &Value) -> Option<Value> {
        let method = msg.get("method")?.as_str()?;
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        if method == "initialize" {
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str) {
                if !name.trim().is_empty() {
                    self.author = name.trim().to_owned();
                }
            }
        }
        let id = msg.get("id")?.clone();
        let result = match method {
            "initialize" => json!({
                "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "kino", "version": env!("CARGO_PKG_VERSION") },
                "instructions": format!("{INSTRUCTIONS}\n\n{}", self.backend.describe()),
            }),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tools::list() }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match self.call(name, args) {
                    Ok(value) => json!({ "content": [{ "type": "text", "text": value.to_string() }] }),
                    Err(message) => json!({ "content": [{ "type": "text", "text": message }], "isError": true }),
                }
            }
            _ => return Some(rpc_error(id, -32601, &format!("méthode inconnue : {method}"))),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    /// Appelle un outil ; renvoie son résultat ou le message d'erreur pour l'agent.
    pub fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        match name {
            "get_project" => {
                let project = self.backend.project();
                Ok(json!({
                    "project": &*project,
                    "durations": sequence_durations(&project),
                    "missing_media": missing_media(&project),
                    "can_undo": self.backend.can_undo(),
                    "can_redo": self.backend.can_redo(),
                }))
            }
            "undo" => self.backend.undo().map(|_| json!({ "ok": true })),
            "get_history" => {
                let history = self.backend.history();
                let steps = |steps: &[Step]| -> Vec<Value> {
                    steps.iter().map(|s| json!({ "author": s.author, "commands": s.commands })).collect()
                };
                Ok(json!({ "done": steps(&history.done), "undone": steps(&history.undone) }))
            }
            "redo" => self.backend.redo().map(|_| json!({ "ok": true })),
            "batch" => {
                let items = args.get("commands").and_then(Value::as_array).ok_or("`commands` (tableau) requis")?;
                let project = self.backend.project();
                let (registry, _) = self.backend.effects();
                let mut commands = Vec::with_capacity(items.len());
                for (i, item) in items.iter().enumerate() {
                    let cmd = serde_json::from_value::<Command>(item.clone())
                        .map_err(|e| format!("commande n°{} invalide : {e}", i + 1))?;
                    let cmd = analyse(cmd, &project)?;
                    effects::check(&cmd, &project, &registry).map_err(|e| format!("commande n°{} : {e}", i + 1))?;
                    commands.push(cmd);
                }
                self.run(commands)
            }
            "list_skills" => Ok(json!({ "skills": self.list_skills() })),
            "list_effects" => {
                let (registry, problems) = self.backend.effects();
                Ok(effects::describe(&registry, &problems))
            }
            "create_effect" => {
                let dir = self.backend.user_effects_dir().ok_or("pas de dossier pour les effets ici")?;
                let (registry, _) = self.backend.effects();
                let created = effects::create(&registry, &dir, &args)?;
                let problems = self.backend.reload_effects();
                // Ce qui concerne cet effet seulement : les autres problèmes sont dans list_effects.
                let tag = format!("« {} »", created.spec.name);
                let mine: Vec<String> = problems.into_iter().filter(|p| p.contains(&tag)).collect();
                Ok(effects::created(&created, &mine))
            }
            "render_frame" => self.render_frame(&args),
            "list_animation_presets" => {
                let (list, problems) = presets::load(self.presets_dir.as_deref());
                Ok(presets::describe(&list, &problems))
            }
            "apply_animation_preset" => self.apply_preset(&args),
            "paste_animation" => self.paste_animation(&args),
            "track_point" => self.track_point(&args),
            "import_srt" => self.import_srt(&args),
            "list_ai_providers" => Ok(self.ai().describe()),
            "detect_silences" | "remove_silences" => self.silences(name == "remove_silences", &args),
            "transcribe_media" => self.transcribe_media(&args),
            "get_transcript" => self.get_transcript(&args),
            "subtitles_from_transcript" => self.subtitles_from_transcript(&args),
            "delete_transcript_words" => self.delete_transcript_words(&args),
            "reframe_sequence" => self.reframe_sequence(&args),
            "generate_media" => self.generate_media(&args),
            "remove_background" => {
                let clip_id = args.get("clip_id").and_then(Value::as_u64).ok_or("`clip_id` requis")?;
                let project = self.backend.project();
                let ai = self.ai();
                let cancel = std::sync::atomic::AtomicBool::new(false);
                let commands = background::remove_background(&ai, &project, clip_id, &cancel, &mut |_| {})?;
                let n = commands.len();
                let created = self.backend.apply(commands, &self.author)?;
                Ok(json!({ "commands": n, "created_ids": created }))
            }
            "detect_scene_cuts" | "split_at_scene_cuts" => self.scene_cuts(name == "split_at_scene_cuts", &args),
            "list_effect_presets" => {
                let (list, problems) = effect_presets::load(self.effect_presets_dir.as_deref());
                Ok(effect_presets::describe(&list, &problems))
            }
            "save_effect_preset" => {
                let dir = self.effect_presets_dir.clone().ok_or("pas de dossier pour les préréglages d'effets ici")?;
                let clip = args.get("clip_id").and_then(Value::as_u64).ok_or("`clip_id` requis")?;
                let name = args.get("name").and_then(Value::as_str).ok_or("`name` requis")?;
                let label = args.get("label").and_then(Value::as_str);
                let description = args.get("description").and_then(Value::as_str).unwrap_or("");
                let project = self.backend.project();
                let (path, preset) = effect_presets::save(&dir, &project, clip, name, label, description)?;
                Ok(json!({ "name": name, "path": path.display().to_string(), "effects": preset.effects.len() }))
            }
            "apply_effect_preset" => {
                let name = args.get("name").and_then(Value::as_str).ok_or("`name` requis")?;
                let clips = clip_ids(&args, "clip_ids")?;
                let replace = args.get("replace").and_then(Value::as_bool).unwrap_or(false);
                let (list, _) = effect_presets::load(self.effect_presets_dir.as_deref());
                let preset = list.iter().find(|p| p.name == name).ok_or_else(|| {
                    let names: Vec<_> = list.iter().map(|p| p.name.as_str()).collect();
                    format!("préréglage « {name} » inconnu ; disponibles : {}", names.join(", "))
                })?;
                let project = self.backend.project();
                let commands = effect_presets::commands(&project, preset, &clips, replace)?;
                let (registry, _) = self.backend.effects();
                for cmd in &commands {
                    effects::check(cmd, &project, &registry)?;
                }
                let commands = effect_presets::resolve(&project, commands)?;
                self.run(commands)
            }
            "export_srt" => {
                let track = args.get("track_id").and_then(Value::as_u64).ok_or("`track_id` requis")?;
                let path = args.get("path").and_then(Value::as_str).ok_or("`path` requis")?;
                let project = self.backend.project();
                let cues =
                    kino_core::cues_of_track(&project, track).ok_or_else(|| format!("piste {track} introuvable"))?;
                if cues.is_empty() {
                    return Err(format!("la piste {track} n'a aucun clip de texte : rien à écrire"));
                }
                std::fs::write(path, kino_core::write_srt(&cues)).map_err(|e| format!("{path} : {e}"))?;
                Ok(json!({ "path": path, "cues": cues.len() }))
            }
            "contact_sheet" => self.contact_sheet(&args),
            "timeline_summary" => {
                let project = self.backend.project();
                let sequence = pick_sequence(&project, &args)?;
                Ok(json!({ "summary": view::timeline_summary(&project, sequence) }))
            }
            "get_playhead" => {
                let (at, playing) = self.backend.playhead()?;
                let fps = self.backend.project().main().settings.fps;
                Ok(json!({ "time": at, "frame": view::frame_index(at, fps), "playing": playing }))
            }
            "set_playhead" => {
                let project = self.backend.project();
                let main = project.main();
                let secs = args.get("time").and_then(Value::as_f64).ok_or("`time` (secondes) requis")?;
                if !(secs.is_finite() && secs >= 0.0) {
                    return Err("`time` doit être un nombre de secondes positif".into());
                }
                let at = main.settings.fps.snap(Time::from_secs(secs)).min(main.duration());
                self.backend.set_playhead(at)?;
                Ok(json!({ "time": at, "frame": view::frame_index(at, main.settings.fps) }))
            }
            "get_selection" => Ok(json!({ "clip_ids": self.backend.selection()? })),
            "select_clips" => {
                let ids = args.get("clip_ids").and_then(Value::as_array).ok_or("`clip_ids` (tableau) requis")?;
                let project = self.backend.project();
                let main = project.main();
                let mut clips = Vec::with_capacity(ids.len());
                for id in ids {
                    let id = id.as_u64().ok_or("`clip_ids` : des entiers")?;
                    if !main.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == id) {
                        return Err(format!("clip {id} introuvable dans la séquence principale"));
                    }
                    if !clips.contains(&id) {
                        clips.push(id);
                    }
                }
                self.backend.select(clips.clone())?;
                Ok(json!({ "clip_ids": clips }))
            }
            "export" => self.export(&args),
            "list_export_presets" => Ok(list_export_presets()),
            "read_skill" => {
                let skill = args.get("name").and_then(Value::as_str).ok_or("`name` requis")?;
                self.read_skill(skill).map(|text| json!({ "name": skill, "content": text }))
            }
            _ if tools::is_command(name) => {
                let mut args = args;
                let map = args.as_object_mut().ok_or("les arguments doivent être un objet")?;
                map.insert("type".into(), json!(name));
                let cmd = serde_json::from_value::<Command>(args).map_err(|e| format!("arguments invalides : {e}"))?;
                let project = self.backend.project();
                let cmd = analyse(cmd, &project)?;
                let (registry, _) = self.backend.effects();
                effects::check(&cmd, &project, &registry)?;
                self.run(vec![cmd])
            }
            _ => Err(format!("outil inconnu : {name}")),
        }
    }

    /// Un préréglage sur un ou plusieurs clips, en un seul lot (un seul Ctrl+Z).
    fn apply_preset(&mut self, args: &Value) -> Result<Value, String> {
        let name = args.get("preset").and_then(Value::as_str).ok_or("`preset` (nom) requis")?;
        let clips = clip_ids(args, "clip_ids")?;
        let duration = match args.get("duration") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_f64().ok_or("`duration` : un nombre de secondes")?),
        };
        let (list, _) = presets::load(self.presets_dir.as_deref());
        let preset = list.iter().find(|p| p.name == name).ok_or_else(|| {
            let names: Vec<_> = list.iter().map(|p| p.name.as_str()).collect();
            format!("préréglage « {name} » inconnu ; il y a : {}", names.join(", "))
        })?;
        let project = self.backend.project();
        let mut commands = Vec::new();
        for id in clips {
            let (seq, _, clip) = presets::locate(&project, id).ok_or_else(|| format!("clip {id} introuvable"))?;
            let frame = (seq.settings.width, seq.settings.height);
            commands.extend(presets::apply(preset, clip, frame, duration).map_err(|e| format!("clip {id} : {e}"))?);
        }
        self.run(commands)
    }

    /// Les animations d'un clip recopiées sur d'autres, en un seul lot.
    fn paste_animation(&mut self, args: &Value) -> Result<Value, String> {
        let from = args.get("from_clip_id").and_then(Value::as_u64).ok_or("`from_clip_id` requis")?;
        let targets = clip_ids(args, "to_clip_ids")?;
        let props: Option<Vec<String>> = match args.get("props") {
            None | Some(Value::Null) => None,
            Some(v) => {
                Some(serde_json::from_value(v.clone()).map_err(|_| "`props` : une liste de noms de propriétés")?)
            }
        };
        let project = self.backend.project();
        let (_, _, source) = presets::locate(&project, from).ok_or_else(|| format!("clip {from} introuvable"))?;
        let mut commands = Vec::new();
        for id in targets {
            let (_, kind, clip) = presets::locate(&project, id).ok_or_else(|| format!("clip {id} introuvable"))?;
            commands.extend(presets::paste(source, clip, kind, props.as_deref()));
        }
        if commands.is_empty() {
            return Err(format!("rien à coller : le clip {from} n'a pas d'animation qui aille sur ces clips"));
        }
        self.run(commands)
    }

    /// Lit un .srt et pose ses répliques (voir l'outil `import_srt`).
    fn import_srt(&mut self, args: &Value) -> Result<Value, String> {
        let path = args.get("path").and_then(Value::as_str).ok_or("`path` requis")?;
        let mut cues = kino_core::read_srt_file(std::path::Path::new(path))?;
        let offset = match args.get("offset") {
            None | Some(Value::Null) => Time::ZERO,
            Some(v) => Time::from_secs(v.as_f64().filter(|s| s.is_finite()).ok_or("`offset` : des secondes")?),
        };
        for cue in &mut cues {
            cue.start = cue.start + offset;
            cue.end = cue.end + offset;
        }
        cues.retain(|c| c.start >= Time::ZERO);
        if cues.is_empty() {
            return Err(format!("{path} : aucune réplique à poser"));
        }
        let style = match args.get("style") {
            None | Some(Value::Null) => Default::default(),
            Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("`style` : {e}"))?,
        };
        let id = |name: &str| args.get(name).and_then(Value::as_u64);
        let count = cues.len();
        let cmd = Command::AddSubtitles { sequence_id: id("sequence_id"), track_id: id("track_id"), cues, style };
        let created = self.backend.apply(vec![cmd], &self.author)?;
        Ok(json!({ "track_id": created[0], "cues": count, "clip_ids": &created[1..] }))
    }

    /// Suit un point d'un clip, puis pose le résultat (voir l'outil `track_point`).
    fn track_point(&mut self, args: &Value) -> Result<Value, String> {
        use kino_analysis::{Target, TrackRequest, TrackerOptions};
        let clip_id = args.get("clip_id").and_then(Value::as_u64).ok_or("`clip_id` requis")?;
        let point: kino_core::Point = serde_json::from_value(args.get("point").cloned().unwrap_or(Value::Null))
            .map_err(|_| "`point` requis : {\"x\": …, \"y\": …} en pixels de la séquence")?;
        let project = self.backend.project();
        let clip = project.clip(clip_id).ok_or_else(|| format!("clip {clip_id} introuvable"))?;
        let secs = |name: &str, default: Time| -> Result<Time, String> {
            match args.get(name) {
                None | Some(Value::Null) => Ok(default),
                Some(v) => v
                    .as_f64()
                    .filter(|s| s.is_finite())
                    .map(Time::from_secs)
                    .ok_or_else(|| format!("`{name}` : un nombre de secondes")),
            }
        };
        let size = |name: &str, default: usize, max: usize| -> Result<usize, String> {
            match args.get(name) {
                None | Some(Value::Null) => Ok(default),
                Some(v) => v
                    .as_u64()
                    .map(|n| n as usize)
                    .filter(|n| (1..=max).contains(n))
                    .ok_or_else(|| format!("`{name}` : un entier de 1 à {max}")),
            }
        };
        let options =
            TrackerOptions { patch: size("patch", 15, 100)?, search: size("search", 32, 200)?, min_score: 0.5 };
        let req =
            TrackRequest { clip_id, at: secs("time", clip.start)?, point, until: secs("until", clip.end())?, options };
        let target = match args.get("apply").and_then(Value::as_str).unwrap_or("none") {
            "none" => None,
            "stabilize" => Some(Target::Stabilize),
            "clip" => Some(Target::Clip(
                args.get("target_clip_id").and_then(Value::as_u64).ok_or("apply clip : `target_clip_id` requis")?,
            )),
            "mask" => Some(Target::Mask {
                clip_id: args.get("target_clip_id").and_then(Value::as_u64).unwrap_or(clip_id),
                mask_id: args.get("mask_id").and_then(Value::as_u64).ok_or("apply mask : `mask_id` requis")?,
            }),
            other => return Err(format!("`apply` : « {other} » inconnu (none, clip, stabilize, mask)")),
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let track = kino_analysis::track_clip(&project, &req, &cancel, &mut |_| {})?;
        let every = if args.get("all_samples").and_then(Value::as_bool) == Some(true) { 1 } else { 10 };
        let last = track.samples.len().saturating_sub(1);
        let samples: Vec<Value> = track
            .samples
            .iter()
            .enumerate()
            .filter(|(i, _)| i % every == 0 || *i == last)
            .map(|(_, s)| {
                json!({
                    "time": s.time.as_secs(),
                    "x": (s.sequence.x * 100.0).round() / 100.0,
                    "y": (s.sequence.y * 100.0).round() / 100.0,
                    "score": (s.score * 1000.0).round() / 1000.0,
                })
            })
            .collect();
        let mut reply = json!({
            "frames": track.samples.len(),
            "lost_at": track.lost_at.map(|t| t.as_secs()),
            "samples": samples,
        });
        if let Some(target) = target {
            let commands = kino_analysis::apply(&project, &track, target)?;
            self.backend.apply(commands, &self.author)?;
            reply["applied"] = json!(true);
        }
        Ok(reply)
    }

    fn run(&mut self, commands: Vec<Command>) -> Result<Value, String> {
        let created = self.backend.apply(commands, &self.author)?;
        Ok(json!({ "ok": true, "created_ids": created }))
    }

    /// Repère les silences de la séquence ; avec `remove`, les retire (un seul Ctrl+Z).
    fn silences(&mut self, remove: bool, args: &Value) -> Result<Value, String> {
        let options = silences::options(args)?;
        let project = self.backend.project();
        let seq = pick_sequence(&project, args)?;
        let (found, warnings) = silences::detect(&project, seq.id, options)?;
        let total: f64 = found.iter().map(|r| (r.end - r.start).as_secs()).sum();
        let mut reply = json!({
            "sequence_id": seq.id,
            "silences": found,
            "count": found.len(),
            "total": total,
            "duration_before": seq.duration(),
        });
        if !warnings.is_empty() {
            reply["warnings"] = json!(warnings);
        }
        if remove && !found.is_empty() {
            self.backend.apply(vec![silences::removal(seq.id, &found)], &self.author)?;
            reply["duration_after"] = json!(self.backend.project().sequence(seq.id).map(|s| s.duration()));
        }
        Ok(reply)
    }

    /// Transcrit un média avec le transcripteur des réglages, et pose la transcription (un seul Ctrl+Z).
    fn transcribe_media(&mut self, args: &Value) -> Result<Value, String> {
        let media_id = args.get("media_id").and_then(Value::as_u64).ok_or("`media_id` requis")?;
        let language = args.get("language").and_then(Value::as_str);
        let project = self.backend.project();
        let ai = self.ai();
        let cmd =
            transcription::transcribe(&ai, &project, media_id, language, &std::sync::atomic::AtomicBool::new(false))?;
        let Command::SetTranscript { transcript: Some(t), .. } = &cmd else {
            unreachable!("toujours une transcription")
        };
        let text = t.text();
        let preview: String = text.chars().take(600).collect();
        let reply = json!({
            "media_id": media_id,
            "language": t.language,
            "provider": t.provider,
            "segments": t.segments.len(),
            "words": t.segments.iter().map(|s| s.words.len()).sum::<usize>(),
            "text": if preview.len() < text.len() { format!("{preview}…") } else { preview },
        });
        self.backend.apply(vec![cmd], &self.author)?;
        Ok(reply)
    }

    /// La transcription d'un média, en temps du média ; avec `clip_id`, en temps de la séquence pour ce clip.
    fn get_transcript(&self, args: &Value) -> Result<Value, String> {
        let project = self.backend.project();
        let clip = match args.get("clip_id").and_then(Value::as_u64) {
            Some(id) => Some(project.clip(id).ok_or(format!("clip {id} introuvable"))?.clone()),
            None => None,
        };
        let media_id = match (&clip, args.get("media_id").and_then(Value::as_u64)) {
            (_, Some(m)) => m,
            (Some(c), None) => match c.source {
                kino_core::Source::Media(m) => m,
                _ => return Err(format!("le clip {} ne vient pas d'un média", c.id)),
            },
            (None, None) => return Err("`media_id` ou `clip_id` requis".into()),
        };
        let media = project.media(media_id).ok_or(format!("média {media_id} introuvable"))?;
        let t = media
            .transcript
            .as_ref()
            .ok_or(format!("le média {media_id} n'a pas de transcription : appelle d'abord transcribe_media"))?;
        let with_words = args.get("words").and_then(Value::as_bool).unwrap_or(false);
        let at = |time: kino_core::Time| -> Value {
            match &clip {
                None => json!(time),
                Some(c) => json!(kino_core::transcript::source_to_sequence(c, time)),
            }
        };
        let segments: Vec<Value> = t
            .segments
            .iter()
            .filter(|s| clip.as_ref().is_none_or(|c| s.end > c.source_in && s.start < c.source_in + c.span()))
            .map(|s| {
                let mut v = json!({ "start": at(s.start), "end": at(s.end), "text": s.text });
                if with_words {
                    v["words"] = s
                        .words
                        .iter()
                        .map(|w| json!({ "start": at(w.start), "end": at(w.end), "text": w.text }))
                        .collect();
                }
                v
            })
            .collect();
        Ok(json!({
            "media_id": media_id,
            "language": t.language,
            "provider": t.provider,
            "time": if clip.is_some() { "sequence" } else { "media" },
            "segments": segments,
        }))
    }

    /// Les répliques d'un clip tirées de la transcription de son média, posées en sous-titres (un seul Ctrl+Z).
    fn subtitles_from_transcript(&mut self, args: &Value) -> Result<Value, String> {
        let clip_id = args.get("clip_id").and_then(Value::as_u64).ok_or("`clip_id` requis")?;
        let project = self.backend.project();
        let clip = project.clip(clip_id).ok_or(format!("clip {clip_id} introuvable"))?;
        let kino_core::Source::Media(media_id) = clip.source else {
            return Err(format!("le clip {clip_id} ne vient pas d'un média"));
        };
        let media = project.media(media_id).ok_or(format!("média {media_id} introuvable"))?;
        let t = media
            .transcript
            .as_ref()
            .ok_or(format!("le média {media_id} n'a pas de transcription : appelle d'abord transcribe_media"))?;
        if !kino_core::transcript::exact_mapping(clip) {
            return Err(format!(
                "le clip {clip_id} est à l'envers ou a une rampe de vitesse : ses répliques ne se placent pas \
                 simplement ; utilise get_transcript et add_subtitles"
            ));
        }
        let cues = kino_core::transcript::clip_cues(clip, t);
        if cues.is_empty() {
            return Err(format!("rien n'est dit dans la partie du média que montre le clip {clip_id}"));
        }
        let style = match args.get("style") {
            None | Some(Value::Null) => Default::default(),
            Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("`style` : {e}"))?,
        };
        let sequence_id = project
            .sequences
            .iter()
            .find(|s| s.tracks.iter().any(|t| t.clips.iter().any(|c| c.id == clip_id)))
            .map(|s| s.id);
        let track_id = args.get("track_id").and_then(Value::as_u64);
        let n = cues.len();
        let created =
            self.backend.apply(vec![Command::AddSubtitles { sequence_id, track_id, cues, style }], &self.author)?;
        Ok(json!({ "cues": n, "created_ids": created }))
    }

    /// Montage par le texte : retire du montage les mots désignés (par leur texte ou leur place) que fait entendre
    /// un clip, image et son ensemble, en un seul Ctrl+Z.
    fn delete_transcript_words(&mut self, args: &Value) -> Result<Value, String> {
        use kino_core::transcript::{find_words, word_ranges, WordRef};
        let clip_id = args.get("clip_id").and_then(Value::as_u64).ok_or("`clip_id` requis")?;
        let project = self.backend.project();
        let clip = project.clip(clip_id).ok_or(format!("clip {clip_id} introuvable"))?;
        let kino_core::Source::Media(media_id) = clip.source else {
            return Err(format!("le clip {clip_id} ne vient pas d'un média"));
        };
        let t = project
            .media(media_id)
            .and_then(|m| m.transcript.as_ref())
            .ok_or(format!("le média {media_id} n'a pas de transcription : appelle d'abord transcribe_media"))?;
        if t.segments.iter().all(|s| s.words.is_empty()) {
            return Err(
                "cette transcription n'a pas le temps de ses mots : retire des plages avec remove_ranges".into()
            );
        }
        let picks: Vec<WordRef> = match (args.get("text").and_then(Value::as_str), args.get("words")) {
            (Some(text), _) => find_words(t, text).ok_or(format!("« {text} » n'est pas dans la transcription"))?,
            (None, Some(words)) => serde_json::from_value(words.clone()).map_err(|e| format!("`words` : {e}"))?,
            (None, None) => return Err("`text` ou `words` requis".into()),
        };
        let padding = match args.get("padding").and_then(Value::as_f64) {
            Some(p) if (0.0..=1.0).contains(&p) => Time::from_secs(p),
            Some(_) => return Err("`padding` : de 0 à 1 seconde".into()),
            None => Time::from_secs(0.05),
        };
        let ranges = word_ranges(clip, t, &picks, padding)?;
        let sequence_id = project
            .sequences
            .iter()
            .find(|s| s.tracks.iter().any(|tr| tr.clips.iter().any(|c| c.id == clip_id)))
            .map(|s| s.id);
        let removed: Vec<String> = picks
            .iter()
            .filter_map(|p| t.segments.get(p.segment).and_then(|s| s.words.get(p.word)).map(|w| w.text.clone()))
            .collect();
        self.backend.apply(vec![Command::RemoveRanges { sequence_id, ranges: ranges.clone() }], &self.author)?;
        Ok(json!({ "removed": removed.join(" "), "ranges": ranges }))
    }

    /// Génère un média par une API (réglages de l'IA) et l'importe dans le projet (un seul Ctrl+Z).
    fn generate_media(&mut self, args: &Value) -> Result<Value, String> {
        use kino_ai::Capability;
        let kind = args.get("kind").and_then(Value::as_str).ok_or("`kind` requis : image, voice, music ou video")?;
        let (capability, media_kind) = match kind {
            "image" => (Capability::GenerateImage, MediaKind::Image),
            "voice" => (Capability::GenerateVoice, MediaKind::Audio),
            "music" => (Capability::GenerateMusic, MediaKind::Audio),
            "video" => (Capability::GenerateVideo, MediaKind::Video),
            other => return Err(format!("`kind` : image, voice, music ou video (reçu « {other} »)")),
        };
        let prompt =
            args.get("prompt").and_then(Value::as_str).filter(|p| !p.trim().is_empty()).ok_or("`prompt` requis")?;
        let ai = self.ai();
        let provider = ai.generator(capability)?;
        let generator = provider.generator().ok_or("ce fournisseur ne génère pas")?;
        let file = generator.generate(capability, prompt, &self.backend.generated_dir())?;
        let project = self.backend.project();
        let cmd = Command::ImportMedia {
            path: file.display().to_string(),
            kind: media_kind,
            duration: None,
            width: None,
            height: None,
            fps: None,
            has_audio: None,
        };
        let cmd = analyse(cmd, &project)?;
        let created = self.backend.apply(vec![cmd], &self.author)?;
        Ok(json!({ "media_id": created.first(), "path": file.display().to_string(), "provider": provider.label() }))
    }

    /// Une séquence au format vertical (ou carré) qui suit le sujet de la séquence d'origine.
    fn reframe_sequence(&mut self, args: &Value) -> Result<Value, String> {
        use kino_analysis::reframe::{reframe_commands, subject_track, ReframeOptions};
        let mut options = ReframeOptions::default();
        if let Some(a) = args.get("aspect").and_then(Value::as_str) {
            options.aspect = parse_aspect(a)?;
        }
        if let Some(v) = args.get("smoothing").filter(|v| !v.is_null()) {
            let v = v.as_f64().filter(|v| (0.2..=10.0).contains(v)).ok_or("`smoothing` : de 0,2 à 10 secondes")?;
            options.smoothing = Time::from_secs(v);
        }
        let project = self.backend.project();
        let seq = pick_sequence(&project, args)?;
        let samples =
            subject_track(&project, seq.id, options, &std::sync::atomic::AtomicBool::new(false), &mut |_| {})?;
        let (commands, new_seq) = reframe_commands(&project, seq.id, &samples, options)?;
        self.backend.apply(commands, &self.author)?;
        let project = self.backend.project();
        let made = project.sequence(new_seq).ok_or("séquence recadrée introuvable")?;
        Ok(json!({
            "sequence_id": new_seq,
            "name": made.name,
            "width": made.settings.width,
            "height": made.settings.height,
            "shots": samples.last().map_or(0, |s| s.shot + 1),
        }))
    }

    /// Repère les changements de plan des vidéos de la séquence ; avec `apply`, coupe les clips (ou pose des
    /// repères avec `as_markers`), en un seul Ctrl+Z.
    fn scene_cuts(&mut self, apply: bool, args: &Value) -> Result<Value, String> {
        use kino_analysis::scene::{cut_commands, sequence_cuts, SceneOptions};
        let mut options = SceneOptions::default();
        if let Some(v) = args.get("threshold").filter(|v| !v.is_null()) {
            let v = v.as_f64().filter(|v| (0.05..=1.0).contains(v)).ok_or("`threshold` : de 0.05 à 1")?;
            options.threshold = v as f32;
        }
        if let Some(v) = args.get("min_shot").filter(|v| !v.is_null()) {
            let v = v.as_f64().filter(|v| (0.04..=60.0).contains(v)).ok_or("`min_shot` : de 0.04 à 60 secondes")?;
            options.min_shot = Time::from_secs(v);
        }
        let as_markers = args.get("as_markers").and_then(Value::as_bool).unwrap_or(false);
        let project = self.backend.project();
        let seq = pick_sequence(&project, args)?;
        let cuts = sequence_cuts(&project, seq.id, options, &std::sync::atomic::AtomicBool::new(false), &mut |_| {})?;
        let list: Vec<Value> = cuts
            .iter()
            .map(|c| json!({ "time": c.time, "clip_id": c.clip_id, "score": (c.score * 1000.0).round() / 1000.0 }))
            .collect();
        let mut reply = json!({ "sequence_id": seq.id, "cuts": list, "count": cuts.len() });
        if apply && !cuts.is_empty() {
            let created = self.backend.apply(cut_commands(seq.id, &cuts, as_markers), &self.author)?;
            reply["created_ids"] = json!(created);
        }
        Ok(reply)
    }

    /// Compose la séquence à un instant et l'écrit en PNG.
    fn render_frame(&mut self, args: &Value) -> Result<Value, String> {
        let project = self.backend.project();
        let sequence = match args.get("sequence_id") {
            None | Some(Value::Null) => project.main(),
            Some(id) => {
                let id = id.as_u64().ok_or("`sequence_id` doit être un entier")?;
                project.sequence(id).ok_or(format!("séquence {id} introuvable"))?
            }
        };
        let secs = args.get("time").and_then(Value::as_f64).ok_or("`time` (secondes) requis")?;
        if !(secs.is_finite() && secs >= 0.0) {
            return Err("`time` doit être un nombre de secondes positif".into());
        }
        let at = sequence.settings.fps.snap(Time::from_secs(secs));
        let scale = match args.get("scale") {
            None | Some(Value::Null) => 1.0,
            Some(v) => v.as_f64().ok_or("`scale` doit être un nombre")?,
        };
        let path = match args.get("path").and_then(Value::as_str) {
            Some(p) => PathBuf::from(absolute(p.to_string())),
            None => std::env::temp_dir().join("kino-rendus").join(format!(
                "sequence-{}-{:.3}s.png",
                sequence.id,
                at.as_secs()
            )),
        };
        if path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() != Some("png") {
            return Err("`path` doit finir par .png".into());
        }
        let gpu = self.backend.gpu()?;
        let (registry, _) = self.backend.effects();
        let id = sequence.id;
        let rendered = kino_render::render_sequence(&gpu, &project, &registry, id, at, scale, &mut self.frames)
            .map_err(|e| e.to_string())?;
        let frame = rendered.image.download(&gpu).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("dossier {} impossible à créer : {e}", dir.display()))?;
        }
        kino_render::write_png(&path, &frame).map_err(|e| e.to_string())?;
        Ok(json!({
            "path": path.to_string_lossy(),
            "sequence_id": id,
            "time": at,
            "width": frame.width,
            "height": frame.height,
            "warnings": rendered.warnings,
            "adapter": gpu.adapter(),
        }))
    }

    /// Une planche-contact : plusieurs images d'une plage sur un seul PNG.
    fn contact_sheet(&mut self, args: &Value) -> Result<Value, String> {
        let project = self.backend.project();
        let sequence = pick_sequence(&project, args)?;
        let duration = sequence.duration();
        if duration == Time::ZERO {
            return Err("la séquence est vide : rien à montrer".into());
        }
        let time = |name: &str, default: Time| -> Result<Time, String> {
            match args.get(name) {
                None | Some(Value::Null) => Ok(default),
                Some(v) => v
                    .as_f64()
                    .filter(|s| s.is_finite() && *s >= 0.0)
                    .map(|s| Time::from_secs(s).min(duration))
                    .ok_or(format!("`{name}` doit être un nombre de secondes positif")),
            }
        };
        let (start, end) = (time("start", Time::ZERO)?, time("end", duration)?);
        if end <= start {
            return Err("`end` doit venir après `start`".into());
        }
        let int = |name: &str, default: u64, max: u64| -> Result<u32, String> {
            match args.get(name) {
                None | Some(Value::Null) => Ok(default as u32),
                Some(v) => v
                    .as_u64()
                    .filter(|n| (1..=max).contains(n))
                    .map(|n| n as u32)
                    .ok_or(format!("`{name}` doit être un entier de 1 à {max}")),
            }
        };
        let count = int("count", 12, 48)?;
        let columns = int("columns", 4, 12)?;
        let tile_width = int("tile_width", 320, 960)?;
        let path = match args.get("path").and_then(Value::as_str) {
            Some(p) => PathBuf::from(absolute(p.to_string())),
            None => std::env::temp_dir().join("kino-rendus").join(format!(
                "planche-{}-{:.3}-{:.3}s.png",
                sequence.id,
                start.as_secs(),
                end.as_secs()
            )),
        };
        if path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() != Some("png") {
            return Err("`path` doit finir par .png".into());
        }
        let times = view::sheet_times(start, end, count, sequence.settings.fps);
        let gpu = self.backend.gpu()?;
        let (registry, _) = self.backend.effects();
        let sheet =
            view::contact_sheet(&gpu, &project, &registry, sequence, times, columns, tile_width, &mut self.frames)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("dossier {} impossible à créer : {e}", dir.display()))?;
        }
        kino_render::write_png(&path, &sheet.frame).map_err(|e| e.to_string())?;
        Ok(json!({
            "path": path.to_string_lossy(),
            "sequence_id": sequence.id,
            "times": sheet.times,
            "columns": sheet.columns,
            "width": sheet.frame.width,
            "height": sheet.frame.height,
            "warnings": sheet.warnings,
        }))
    }

    /// Exporte une séquence ; bloque jusqu'à la fin (progression sur stderr).
    fn export(&mut self, args: &Value) -> Result<Value, String> {
        let path = args.get("path").and_then(Value::as_str).ok_or("`path` requis (fichier à écrire)")?;
        let preset = args.get("preset").and_then(Value::as_str).unwrap_or("youtube_1080p");
        let sequence_id = match args.get("sequence_id") {
            None | Some(Value::Null) => None,
            Some(id) => Some(id.as_u64().ok_or("`sequence_id` doit être un entier")?),
        };
        let time = |name: &str| -> Result<Option<Time>, String> {
            match args.get(name) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => {
                    let s = v.as_f64().filter(|s| s.is_finite() && *s >= 0.0);
                    Ok(Some(Time::from_secs(s.ok_or(format!("`{name}` doit être un nombre de secondes positif"))?)))
                }
            }
        };
        let project = self.backend.project();
        let sequence = match sequence_id {
            None => project.main(),
            Some(id) => project.sequence(id).ok_or(format!("séquence {id} introuvable"))?,
        };
        let range = match (time("start")?, time("end")?) {
            (None, None) => None,
            (start, end) => Some((start.unwrap_or(Time::ZERO), end.unwrap_or(sequence.duration()))),
        };
        let encoder = args.get("encoder").and_then(Value::as_str).map(str::to_owned);
        let request = kino_export::ExportRequest {
            sequence_id,
            preset: preset.to_owned(),
            path: PathBuf::from(absolute(path.to_owned())),
            range,
            encoder,
        };
        let gpu = self.backend.gpu()?;
        let (registry, _) = self.backend.effects();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut last = std::time::Instant::now();
        let mut report = |p: kino_export::Progress| {
            if last.elapsed().as_secs_f64() >= 2.0 {
                last = std::time::Instant::now();
                eprintln!("export : {:?} {}/{}", p.stage, p.done, p.total);
            }
        };
        let done = kino_export::export(&gpu, &project, &registry, &request, &cancel, &mut report)
            .map_err(|e| e.to_string())?;
        serde_json::to_value(done).map_err(|e| e.to_string())
    }

    /// Les skills de tous les dossiers ; à nom égal, le premier dossier gagne.
    fn list_skills(&self) -> Vec<Value> {
        skills::list(&self.backend.skill_dirs())
            .into_iter()
            .map(|s| json!({ "name": s.name, "summary": s.summary, "origin": s.origin.id() }))
            .collect()
    }

    fn read_skill(&self, name: &str) -> Result<String, String> {
        skills::read(&self.backend.skill_dirs(), name)
    }
}

pub fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// La séquence de `sequence_id`, ou la principale.
fn pick_sequence<'a>(project: &'a Project, args: &Value) -> Result<&'a kino_core::Sequence, String> {
    match args.get("sequence_id") {
        None | Some(Value::Null) => Ok(project.main()),
        Some(id) => {
            let id = id.as_u64().ok_or("`sequence_id` doit être un entier")?;
            project.sequence(id).ok_or(format!("séquence {id} introuvable"))
        }
    }
}

/// « 9:16 » → (9, 16).
fn parse_aspect(text: &str) -> Result<(u32, u32), String> {
    let bad = || format!("`aspect` : « largeur:hauteur », par exemple 9:16, 4:5 ou 1:1 (reçu « {text} »)");
    let (w, h) = text.split_once(':').ok_or_else(bad)?;
    let (w, h): (u32, u32) = (w.trim().parse().map_err(|_| bad())?, h.trim().parse().map_err(|_| bad())?);
    if w == 0 || h == 0 || w > 100 || h > 100 {
        return Err(bad());
    }
    Ok((w, h))
}

/// Durée de chaque séquence : l'agent n'a pas à la recalculer depuis les clips.
fn sequence_durations(project: &Project) -> Vec<Value> {
    project.sequences.iter().map(|s| json!({ "sequence_id": s.id, "duration": s.duration() })).collect()
}

/// Médias dont le fichier n'est plus à sa place : à reconnecter avec relink_media.
fn missing_media(project: &Project) -> Vec<u64> {
    project.media.iter().filter(|m| !Path::new(&m.path).exists()).map(|m| m.id).collect()
}

/// Les préréglages d'export, et les encodeurs vidéo qui marchent sur cette machine.
fn list_export_presets() -> Value {
    use kino_export::VideoCodec;
    let encoders: serde_json::Map<String, Value> =
        [("h264", VideoCodec::H264), ("h265", VideoCodec::H265), ("prores", VideoCodec::ProRes)]
            .into_iter()
            .map(|(name, codec)| (name.to_owned(), json!(kino_export::usable_encoders(codec))))
            .collect();
    json!({ "presets": kino_export::PRESETS, "working_encoders": encoders })
}

/// Chemin absolu, pris depuis le dossier où tourne le serveur : c'est ce
/// fichier-là que ffprobe vient de lire.
fn absolute(path: String) -> String {
    std::path::absolute(&path).map(|p| p.to_string_lossy().into_owned()).unwrap_or(path)
}

/// Pour un import ou une reconnexion, on lit le fichier avec ffprobe et on
/// complète ce que l'agent n'a pas donné : il n'a en général qu'à fournir le
/// chemin (et le type à l'import).
fn analyse(cmd: Command, project: &Project) -> Result<Command, String> {
    if let Command::RelinkMedia { media_id, path, duration, width, height, fps, has_audio } = cmd {
        let path = absolute(path);
        let kind = project.media(media_id).map(|m| m.kind);
        return match (kino_media::probe(Path::new(&path)), kind) {
            (Ok(info), Some(kind)) if info.kind != kind => Err(format!(
                "d'après ffprobe, {path} est {}, alors que le média {media_id} est {}",
                kind_name(info.kind),
                kind_name(kind)
            )),
            (Ok(info), _) => Ok(Command::RelinkMedia {
                media_id,
                path,
                duration: duration.or(info.duration),
                width: width.or(info.width),
                height: height.or(info.height),
                fps: fps.or(info.fps),
                has_audio: has_audio.or(Some(info.has_audio())),
            }),
            // Fichier pas encore là (projet ouvert sur une autre machine) :
            // seul le chemin change, le cœur garde ce qu'il savait.
            (Err(_), _) => Ok(Command::RelinkMedia { media_id, path, duration, width, height, fps, has_audio }),
        };
    }
    let Command::ImportMedia { path, kind, duration, width, height, fps, has_audio } = cmd else {
        return Ok(cmd);
    };
    let path = absolute(path);
    match kino_media::probe(Path::new(&path)) {
        Ok(info) if info.kind != kind => Err(format!(
            "d'après ffprobe, {path} est {}, pas {} : corrige `kind`",
            kind_name(info.kind),
            kind_name(kind)
        )),
        Ok(info) => Ok(Command::ImportMedia {
            path,
            kind,
            duration: duration.or(info.duration),
            width: width.or(info.width),
            height: height.or(info.height),
            fps: fps.or(info.fps),
            has_audio: has_audio.or(Some(info.has_audio())),
        }),
        // Fichier illisible : si l'agent a donné l'essentiel, on lui fait
        // confiance (la validation du cœur dira s'il manque quelque chose).
        Err(_) if duration.is_some() || kind == MediaKind::Image => {
            Ok(Command::ImportMedia { path, kind, duration, width, height, fps, has_audio })
        }
        Err(e) => Err(format!("{e} (ou précise `duration`)")),
    }
}

fn kind_name(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => "une vidéo",
        MediaKind::Audio => "un son",
        MediaKind::Image => "une image",
    }
}

/// Une liste d'identifiants de clips (`name`), ou un seul dans `clip_id`.
fn clip_ids(args: &Value, name: &str) -> Result<Vec<u64>, String> {
    if let Some(id) = args.get("clip_id").and_then(Value::as_u64) {
        return Ok(vec![id]);
    }
    let list =
        args.get(name).and_then(Value::as_array).ok_or_else(|| format!("`{name}` (liste d'identifiants) requis"))?;
    let ids: Option<Vec<u64>> = list.iter().map(Value::as_u64).collect();
    match ids {
        Some(ids) if !ids.is_empty() => Ok(ids),
        _ => Err(format!("`{name}` : une liste non vide d'identifiants de clips")),
    }
}
