//! Serveur MCP de Kino (stdio, JSON-RPC, une ligne par message).
//!
//! Il expose les commandes de `kino-core` comme des outils : n'importe quel
//! agent compatible MCP (Claude Code, Codex, Gemini CLI...) peut donc monter
//! un projet. Le nom d'un outil est le `type` de la commande correspondante.

use kino_core::{Command, Editor, MediaKind, Project, Time};
use kino_render::{EffectRegistry, Gpu, MediaFrames};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

mod effects;
mod tools;

const INSTRUCTIONS: &str = "Kino est un logiciel de montage vidéo. Appelle `get_project` pour voir l'état \
(séquences, pistes, clips, identifiants) avant de modifier. Un projet contient une ou plusieurs \
séquences (des timelines) ; la première est la séquence principale. Tous les temps sont en secondes et alignés sur la grille \
d'images. Pour plusieurs modifications liées, utilise `batch` (tout ou rien, un seul undo). \
`list_skills` donne les guides .md du projet : lis ceux qui concernent la tâche avant de monter. \
`list_effects` donne les effets et transitions avec leurs paramètres ; `render_frame` écrit une image \
PNG de la séquence à un instant, pour vérifier le résultat. `export` écrit le fichier final (vidéo, son ou \nimages) selon un préréglage de `list_export_presets`.";

struct Server {
    editor: Editor,
    project_path: PathBuf,
    skills_dir: PathBuf,
    effects: EffectRegistry,
    effect_problems: Vec<String>,
    /// Ouverte au premier rendu seulement : la plupart des sessions n'en ont pas besoin.
    gpu: Option<Gpu>,
    frames: MediaFrames,
}

fn main() {
    let mut project_path = PathBuf::from("project.kino");
    let mut skills_dir = PathBuf::from("skills");
    let mut effect_dirs = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--project", Some(v)) => project_path = PathBuf::from(v),
            ("--skills", Some(v)) => skills_dir = PathBuf::from(v),
            ("--effects", Some(v)) => effect_dirs.push(PathBuf::from(v)),
            _ => {
                eprintln!("usage : kino-mcp [--project fichier.kino] [--skills dossier] [--effects dossier]…");
                std::process::exit(2);
            }
        }
    }

    let editor = if project_path.exists() {
        match Editor::load(&project_path) {
            Ok(editor) => editor,
            Err(e) => {
                eprintln!("impossible d'ouvrir {} : {e}", project_path.display());
                std::process::exit(1);
            }
        }
    } else {
        let name = project_path.file_stem().and_then(|s| s.to_str()).unwrap_or("projet");
        Editor::new(Project::new(name))
    };

    let dirs: Vec<&Path> = effect_dirs.iter().map(PathBuf::as_path).collect();
    let (effects, effect_problems) = EffectRegistry::load(&dirs);
    for problem in &effect_problems {
        eprintln!("{problem}");
    }
    let frames = MediaFrames::new(512 << 20);
    let mut server = Server { editor, project_path, skills_dir, effects, effect_problems, gpu: None, frames };
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    // stdout est réservé au protocole ; les messages humains vont sur stderr.
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => server.handle(&msg),
            Err(e) => Some(rpc_error(Value::Null, -32700, &format!("JSON invalide : {e}"))),
        };
        if let Some(response) = response {
            if writeln!(stdout, "{response}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

impl Server {
    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let method = msg.get("method")?.as_str()?;
        // Sans `id`, c'est une notification : jamais de réponse.
        let id = msg.get("id")?.clone();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => json!({
                "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "kino", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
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

    fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        match name {
            "get_project" => Ok(json!({
                "project": self.editor.project(),
                "durations": self.sequence_durations(),
                "missing_media": self.missing_media(),
                "can_undo": self.editor.can_undo(),
                "can_redo": self.editor.can_redo(),
            })),
            "undo" | "redo" => {
                let done = if name == "undo" { self.editor.undo() } else { self.editor.redo() };
                if !done {
                    return Err(format!("rien à {}", if name == "undo" { "annuler" } else { "rétablir" }));
                }
                self.save()?;
                Ok(json!({ "ok": true }))
            }
            "batch" => {
                let items = args.get("commands").and_then(Value::as_array).ok_or("`commands` (tableau) requis")?;
                let mut commands = Vec::with_capacity(items.len());
                for (i, item) in items.iter().enumerate() {
                    let cmd = serde_json::from_value::<Command>(item.clone())
                        .map_err(|e| format!("commande n°{} invalide : {e}", i + 1))?;
                    let cmd = analyse(cmd, self.editor.project())?;
                    effects::check(&cmd, self.editor.project(), &self.effects)
                        .map_err(|e| format!("commande n°{} : {e}", i + 1))?;
                    commands.push(cmd);
                }
                self.run(&commands)
            }
            "list_skills" => Ok(json!({ "skills": self.list_skills() })),
            "list_effects" => Ok(effects::describe(&self.effects, &self.effect_problems)),
            "render_frame" => self.render_frame(&args),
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
                let cmd = analyse(cmd, self.editor.project())?;
                effects::check(&cmd, self.editor.project(), &self.effects)?;
                self.run(&[cmd])
            }
            _ => Err(format!("outil inconnu : {name}")),
        }
    }

    /// Durée de chaque séquence : l'agent n'a pas à la recalculer depuis les clips.
    fn sequence_durations(&self) -> Vec<Value> {
        let sequences = &self.editor.project().sequences;
        sequences.iter().map(|s| json!({ "sequence_id": s.id, "duration": s.duration() })).collect()
    }

    /// Médias dont le fichier n'est plus à sa place : à reconnecter avec relink_media.
    fn missing_media(&self) -> Vec<u64> {
        let media = &self.editor.project().media;
        media.iter().filter(|m| !Path::new(&m.path).exists()).map(|m| m.id).collect()
    }

    fn run(&mut self, commands: &[Command]) -> Result<Value, String> {
        let created = self.editor.apply_batch(commands).map_err(|e| e.to_string())?;
        self.save()?;
        Ok(json!({ "ok": true, "created_ids": created }))
    }

    fn save(&self) -> Result<(), String> {
        self.editor.save(&self.project_path).map_err(|e| format!("modification faite mais sauvegarde impossible : {e}"))
    }

    /// Compose la séquence à un instant et l'écrit en PNG.
    fn render_frame(&mut self, args: &Value) -> Result<Value, String> {
        let project = self.editor.project();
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
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new().map_err(|e| e.to_string())?);
        }
        let gpu = self.gpu.as_ref().expect("ouverte juste avant");
        let id = sequence.id;
        let rendered = kino_render::render_sequence(gpu, project, &self.effects, id, at, scale, &mut self.frames)
            .map_err(|e| e.to_string())?;
        let frame = rendered.image.download(gpu).map_err(|e| e.to_string())?;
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
        let sequence = match sequence_id {
            None => self.editor.project().main(),
            Some(id) => self.editor.project().sequence(id).ok_or(format!("séquence {id} introuvable"))?,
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
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new().map_err(|e| e.to_string())?);
        }
        let gpu = self.gpu.as_ref().expect("ouverte juste avant");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut last = std::time::Instant::now();
        let mut report = |p: kino_export::Progress| {
            if last.elapsed().as_secs_f64() >= 2.0 {
                last = std::time::Instant::now();
                eprintln!("export : {:?} {}/{}", p.stage, p.done, p.total);
            }
        };
        let done = kino_export::export(gpu, self.editor.project(), &self.effects, &request, &cancel, &mut report)
            .map_err(|e| e.to_string())?;
        serde_json::to_value(done).map_err(|e| e.to_string())
    }

    fn list_skills(&self) -> Vec<Value> {
        let Ok(entries) = std::fs::read_dir(&self.skills_dir) else { return Vec::new() };
        let mut skills: Vec<(String, String)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension()?.to_str()? != "md" {
                    return None;
                }
                let name = path.file_stem()?.to_str()?.to_string();
                // Première ligne non vide = résumé (souvent le titre).
                let text = std::fs::read_to_string(&path).ok()?;
                let summary = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                Some((name, summary.trim_start_matches('#').trim().to_string()))
            })
            .collect();
        skills.sort();
        skills.into_iter().map(|(name, summary)| json!({ "name": name, "summary": summary })).collect()
    }

    fn read_skill(&self, name: &str) -> Result<String, String> {
        // Un nom simple uniquement : pas question de sortir du dossier des skills.
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            return Err("nom de skill invalide".into());
        }
        std::fs::read_to_string(self.skills_dir.join(format!("{name}.md")))
            .map_err(|_| format!("skill `{name}` introuvable"))
    }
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
