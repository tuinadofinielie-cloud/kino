//! « Brancher Kino » : la configuration MCP qui fait connaître `kino-mcp` à un
//! agent (Claude Code, Codex, Gemini CLI). On calcule d'abord ce qui serait
//! écrit (fichier, contenu complet, ce qui existait), l'interface le montre,
//! et rien n'est écrit sans confirmation. Ce que le fichier contenait déjà
//! (autres serveurs, réglages) est gardé.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Le nom du serveur dans la configuration des agents.
pub const SERVER_NAME: &str = "kino";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Codex,
    GeminiCli,
}

impl Agent {
    pub const ALL: [Agent; 3] = [Agent::ClaudeCode, Agent::Codex, Agent::GeminiCli];

    pub fn name(self) -> &'static str {
        match self {
            Agent::ClaudeCode => "Claude Code",
            Agent::Codex => "Codex",
            Agent::GeminiCli => "Gemini CLI",
        }
    }

    /// L'agent qui correspond à un programme du terminal (par sa commande).
    pub fn for_command(command: &str) -> Option<Agent> {
        // Le nom du programme seul, quel que soit le séparateur : un chemin
        // Windows (`C:\outils\codex.exe`) doit être reconnu partout.
        let name = command.rsplit(['/', '\\']).next()?;
        let stem = Path::new(name).file_stem()?.to_str()?.to_lowercase();
        match stem.as_str() {
            "claude" => Some(Agent::ClaudeCode),
            "codex" => Some(Agent::Codex),
            "gemini" => Some(Agent::GeminiCli),
            _ => None,
        }
    }
}

/// Où sont les choses sur cette machine.
pub struct Places {
    /// Le dossier du projet ouvert (`None` : projet jamais enregistré).
    pub project_dir: Option<PathBuf>,
    /// Le fichier du projet, passé à `kino-mcp` pour qu'il sache lequel servir.
    pub project_file: Option<PathBuf>,
    /// Le dossier personnel (`%USERPROFILE%`).
    pub home: Option<PathBuf>,
    /// `kino-mcp.exe` (à côté de `kino.exe`).
    pub kino_mcp: PathBuf,
}

impl Places {
    /// Pour l'application : `kino-mcp.exe` à côté du programme en cours.
    pub fn here(project_file: Option<PathBuf>) -> Places {
        let exe = if cfg!(windows) { "kino-mcp.exe" } else { "kino-mcp" };
        let kino_mcp = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(exe)))
            .unwrap_or_else(|| PathBuf::from(exe));
        Places {
            project_dir: project_file.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)),
            project_file,
            home: std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from),
            kino_mcp,
        }
    }

    fn args(&self) -> Vec<String> {
        match &self.project_file {
            Some(file) => vec!["--project".into(), file.display().to_string()],
            None => Vec::new(),
        }
    }
}

/// Ce que « Brancher Kino » écrirait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub agent: Agent,
    pub path: PathBuf,
    /// Le contenu complet du fichier après l'écriture.
    pub content: String,
    /// Le fichier existait (son contenu est gardé, seul `kino` change).
    pub existed: bool,
    /// Kino y était déjà, avec exactement cette configuration : rien à faire.
    pub unchanged: bool,
    /// Ce qui mérite d'être dit avant d'écrire (kino-mcp introuvable…).
    pub warnings: Vec<String>,
}

/// Calcule ce qu'il faudrait écrire pour `agent`.
pub fn plan(agent: Agent, places: &Places) -> Result<Plan, String> {
    let path = match agent {
        Agent::ClaudeCode => places
            .project_dir
            .as_ref()
            .ok_or("enregistre d'abord le projet : Claude Code lit `.mcp.json` dans son dossier")?
            .join(".mcp.json"),
        Agent::GeminiCli => places
            .project_dir
            .as_ref()
            .ok_or("enregistre d'abord le projet : Gemini CLI lit `.gemini/settings.json` dans son dossier")?
            .join(".gemini")
            .join("settings.json"),
        Agent::Codex => places.home.as_ref().ok_or("dossier personnel introuvable")?.join(".codex").join("config.toml"),
    };
    let before = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{} illisible : {e}", path.display())),
    };
    let command = places.kino_mcp.display().to_string();
    let args = places.args();
    let content = match agent {
        Agent::ClaudeCode | Agent::GeminiCli => json_config(before.as_deref(), &command, &args, &path)?,
        Agent::Codex => toml_config(before.as_deref().unwrap_or(""), &command, &args),
    };
    let mut warnings = Vec::new();
    if !places.kino_mcp.exists() {
        warnings
            .push(format!("{} n'existe pas encore : compile-le (cargo build --release)", places.kino_mcp.display()));
    }
    if agent == Agent::Codex {
        warnings.push("Codex lit ce fichier pour tous ses projets : Kino y sera proposé partout".into());
    }
    if places.project_file.is_none() {
        warnings.push("projet sans fichier : kino-mcp servira le projet ouvert dans l'application".into());
    }
    Ok(Plan {
        agent,
        unchanged: before.as_deref() == Some(content.as_str()),
        existed: before.is_some(),
        path,
        content,
        warnings,
    })
}

/// Écrit le fichier du plan (dossier créé si besoin).
pub fn apply(plan: &Plan) -> Result<(), String> {
    if let Some(dir) = plan.path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    }
    std::fs::write(&plan.path, &plan.content).map_err(|e| format!("{} : {e}", plan.path.display()))
}

/// `{"mcpServers": {"kino": {...}}}` dans un JSON existant ou neuf.
fn json_config(before: Option<&str>, command: &str, args: &[String], path: &Path) -> Result<String, String> {
    let mut root = match before.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => serde_json::from_str::<Value>(text).map_err(|e| {
            format!("{} n'est pas du JSON valide ({e}) : corrige-le d'abord, rien n'a été écrit", path.display())
        })?,
        None => json!({}),
    };
    let object = root.as_object_mut().ok_or_else(|| format!("{} doit contenir un objet JSON", path.display()))?;
    let servers = object.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
    let servers =
        servers.as_object_mut().ok_or_else(|| format!("`mcpServers` de {} doit être un objet", path.display()))?;
    servers.insert(SERVER_NAME.into(), json!({ "command": command, "args": args }));
    let mut text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// Une chaîne TOML entre guillemets (barres obliques inverses et guillemets échappés).
fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// La section `[mcp_servers.kino]` remplacée (ou ajoutée) dans le TOML de Codex,
/// le reste du fichier gardé ligne pour ligne.
fn toml_config(before: &str, command: &str, args: &[String]) -> String {
    let header = format!("[mcp_servers.{SERVER_NAME}]");
    let args: Vec<String> = args.iter().map(|a| toml_string(a)).collect();
    let section = format!("{header}\ncommand = {}\nargs = [{}]\n", toml_string(command), args.join(", "));
    let mut out = String::new();
    let mut skipping = false;
    let mut replaced = false;
    for line in before.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            let was_skipping = skipping;
            skipping = trimmed == header || trimmed.starts_with(&format!("[mcp_servers.{SERVER_NAME}."));
            if trimmed == header {
                out.push_str(&section);
                replaced = true;
            } else if was_skipping && !skipping {
                // La ligne vide qui séparait notre section de la suivante.
                out.push('\n');
            }
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&section);
    }
    out
}
