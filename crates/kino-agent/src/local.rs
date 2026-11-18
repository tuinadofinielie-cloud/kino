//! Le rendez-vous entre l'application et `kino-mcp` : le fichier `agent.json`
//! (port et jeton du serveur local de l'application) et la poignée de main.
//!
//! Un client se connecte à `127.0.0.1:port`, envoie le jeton sur une ligne, et
//! reçoit `{"ok":true,"project":chemin|null}` ; ensuite, MCP comme en stdio
//! (une requête JSON par ligne).

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Variable d'environnement qui donne un autre chemin pour `agent.json`
/// (le terminal intégré la passe aux agents qu'il lance).
pub const ENV: &str = "KINO_AGENT";

/// Ce que contient `agent.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

impl Info {
    pub fn read(path: &Path) -> Option<Info> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
}

/// `%LOCALAPPDATA%\Kino\agent.json`.
pub fn default_info_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Kino")
        .join("agent.json")
}

/// La ligne de bienvenue du serveur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub ok: bool,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Une connexion acceptée : lire par `input`, écrire dans `output`.
pub struct Connection {
    pub input: BufReader<TcpStream>,
    pub output: TcpStream,
    /// Le projet ouvert dans l'application (`None` s'il n'a jamais été enregistré).
    pub project: Option<PathBuf>,
}

/// Se branche sur l'application décrite par `info_path`. `Err` dit pourquoi
/// (pas de fichier, application fermée, jeton refusé…).
pub fn connect(info_path: &Path) -> Result<Connection, String> {
    let info = Info::read(info_path).ok_or_else(|| format!("{} absent ou illisible", info_path.display()))?;
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    // Une application fermée sans retirer son fichier (plantage) : la connexion échoue tout de suite.
    let output = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("application injoignable sur le port {} : {e}", info.port))?;
    output.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    // Des messages courts dans les deux sens : pas d'attente pour regrouper les paquets.
    output.set_nodelay(true).map_err(|e| e.to_string())?;
    let mut input = BufReader::new(output.try_clone().map_err(|e| e.to_string())?);
    let mut writer = output.try_clone().map_err(|e| e.to_string())?;
    writeln!(writer, "{}", info.token).map_err(|e| e.to_string())?;
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| format!("pas de réponse de l'application : {e}"))?;
    let hello: Hello = serde_json::from_str(&line).map_err(|e| format!("réponse inattendue de l'application : {e}"))?;
    if !hello.ok {
        return Err(hello.error.unwrap_or_else(|| "connexion refusée".into()));
    }
    output.set_read_timeout(None).map_err(|e| e.to_string())?;
    Ok(Connection { input, output, project: hello.project.map(PathBuf::from) })
}

/// Deux chemins désignent-ils le même fichier ? Absolus, et sans tenir compte
/// de la casse sous Windows.
pub fn same_file(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return a == b;
    }
    let absolute = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let (a, b) = (absolute(a), absolute(b));
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}
