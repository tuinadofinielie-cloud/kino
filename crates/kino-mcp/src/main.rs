//! Serveur MCP de Kino (stdio, JSON-RPC, une ligne par message).
//!
//! Il expose les commandes de `kino-core` comme des outils : n'importe quel
//! agent compatible MCP (Claude Code, Codex, Gemini CLI...) peut donc monter
//! un projet. Le nom d'un outil est le `type` de la commande correspondante.

use kino_core::{Command, Editor, MediaKind, Project, Time};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

mod tools;

const INSTRUCTIONS: &str = "Kino est un logiciel de montage vidéo. Appelle `get_project` pour voir l'état \
(pistes, clips, identifiants) avant de modifier. Tous les temps sont en secondes et alignés sur la grille \
d'images. Pour plusieurs modifications liées, utilise `batch` (tout ou rien, un seul undo). \
`list_skills` donne les guides .md du projet : lis ceux qui concernent la tâche avant de monter.";

struct Server {
    editor: Editor,
    project_path: PathBuf,
    skills_dir: PathBuf,
}

fn main() {
    let mut project_path = PathBuf::from("project.kino");
    let mut skills_dir = PathBuf::from("skills");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--project", Some(v)) => project_path = PathBuf::from(v),
            ("--skills", Some(v)) => skills_dir = PathBuf::from(v),
            _ => {
                eprintln!("usage : kino-mcp [--project fichier.kino] [--skills dossier]");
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

    let mut server = Server { editor, project_path, skills_dir };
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
                "duration": self.editor.project().duration(),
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
                    commands.push(probe_duration(cmd)?);
                }
                self.run(&commands)
            }
            "list_skills" => Ok(json!({ "skills": self.list_skills() })),
            "read_skill" => {
                let skill = args.get("name").and_then(Value::as_str).ok_or("`name` requis")?;
                self.read_skill(skill).map(|text| json!({ "name": skill, "content": text }))
            }
            _ if tools::is_command(name) => {
                let mut args = args;
                let map = args.as_object_mut().ok_or("les arguments doivent être un objet")?;
                map.insert("type".into(), json!(name));
                let cmd = serde_json::from_value::<Command>(args).map_err(|e| format!("arguments invalides : {e}"))?;
                self.run(&[probe_duration(cmd)?])
            }
            _ => Err(format!("outil inconnu : {name}")),
        }
    }

    fn run(&mut self, commands: &[Command]) -> Result<Value, String> {
        let created = self.editor.apply_batch(commands).map_err(|e| e.to_string())?;
        self.save()?;
        Ok(json!({ "ok": true, "created_ids": created }))
    }

    fn save(&self) -> Result<(), String> {
        self.editor.save(&self.project_path).map_err(|e| format!("modification faite mais sauvegarde impossible : {e}"))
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

/// Si un import ne précise pas la durée, on la demande à `ffprobe`
/// (fourni avec FFmpeg). L'agent n'a ainsi qu'à donner le chemin.
fn probe_duration(cmd: Command) -> Result<Command, String> {
    match cmd {
        Command::ImportMedia { path, kind, duration: None } if kind != MediaKind::Image => {
            let duration = ffprobe_duration(Path::new(&path))?;
            Ok(Command::ImportMedia { path, kind, duration: Some(duration) })
        }
        other => Ok(other),
    }
}

fn ffprobe_duration(path: &Path) -> Result<Time, String> {
    if !path.exists() {
        return Err(format!("fichier introuvable : {}", path.display()));
    }
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .map_err(|_| "ffprobe introuvable : installe FFmpeg ou précise `duration`".to_string())?;
    let text = String::from_utf8_lossy(&output.stdout);
    match text.trim().parse::<f64>() {
        Ok(secs) if secs.is_finite() && secs > 0.0 => Ok(Time::from_secs(secs)),
        _ => Err(format!("ffprobe n'a pas pu lire la durée de {} : précise `duration`", path.display())),
    }
}
