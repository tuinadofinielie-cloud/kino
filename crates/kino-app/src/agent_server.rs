//! Le serveur local des agents : les mêmes outils MCP que `kino-mcp`, mais sur
//! le projet ouvert dans l'application. Chaque modification passe par la
//! session, comme un geste de l'interface : on la voit aussitôt, elle s'annule
//! avec Ctrl+Z et l'historique porte le nom de l'agent.
//!
//! Écoute sur `127.0.0.1` seulement, sur un port choisi par le système. Le
//! port et un jeton tiré au hasard sont écrits dans `agent.json` (dossier
//! local de l'utilisateur) ; un client envoie d'abord le jeton sur une ligne,
//! reçoit `{"ok":true,…}`, puis parle MCP (une requête JSON par ligne).

use kino_agent::{Backend, Server};
use kino_core::{Command, History, Id, Project};
use kino_render::{EffectRegistry, Gpu};
use kino_session::{Call, Handle};
use serde_json::json;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Temps laissé à la session pour répondre à une modification.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Le jeton doit arriver vite ; ensuite l'agent peut réfléchir aussi longtemps qu'il veut.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Intervalle entre deux regards sur le drapeau d'arrêt pendant qu'un client se tait.
const POLL: Duration = Duration::from_millis(200);

/// Ce que partagent tous les clients : la session courante (remplacée quand
/// l'application ouvre un autre projet), les effets, la carte.
pub struct Shared {
    session: Mutex<Option<Handle>>,
    effects: Arc<EffectRegistry>,
    gpu: Arc<Gpu>,
    skills: Vec<PathBuf>,
}

impl Shared {
    fn handle(&self) -> Result<Handle, String> {
        self.session.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| "aucun projet ouvert".to_string())
    }
}

/// Le projet ouvert dans l'application, vu par un agent.
pub struct SessionBackend {
    shared: Arc<Shared>,
}

impl SessionBackend {
    fn call(&self, call: Call) -> Result<Vec<Id>, String> {
        self.shared.handle()?.call(call, CALL_TIMEOUT)
    }

    fn snapshot(&self) -> Option<kino_session::Snapshot> {
        self.shared.handle().ok().map(|h| h.snapshot())
    }
}

impl Backend for SessionBackend {
    fn project(&self) -> Arc<Project> {
        self.snapshot().map(|s| s.project).unwrap_or_else(|| Arc::new(Project::new("")))
    }

    fn apply(&mut self, commands: Vec<Command>, author: &str) -> Result<Vec<Id>, String> {
        self.call(Call::Apply { commands, author: author.to_owned() })
    }

    fn undo(&mut self) -> Result<(), String> {
        self.call(Call::Undo).map(|_| ())
    }

    fn redo(&mut self) -> Result<(), String> {
        self.call(Call::Redo).map(|_| ())
    }

    fn can_undo(&self) -> bool {
        self.snapshot().is_some_and(|s| s.can_undo)
    }

    fn can_redo(&self) -> bool {
        self.snapshot().is_some_and(|s| s.can_redo)
    }

    fn history(&self) -> History {
        self.snapshot().map(|s| (*s.history).clone()).unwrap_or_default()
    }

    fn effects(&self) -> (Arc<EffectRegistry>, Vec<String>) {
        (Arc::clone(&self.shared.effects), Vec::new())
    }

    fn skill_dirs(&self) -> Vec<PathBuf> {
        self.shared.skills.clone()
    }

    fn gpu(&mut self) -> Result<Arc<Gpu>, String> {
        Ok(Arc::clone(&self.shared.gpu))
    }

    fn describe(&self) -> String {
        let place = match self.snapshot().and_then(|s| s.path) {
            Some(path) => format!("le projet {}", path.display()),
            None => "un projet pas encore enregistré".to_string(),
        };
        format!(
            "Mode application : tu travailles dans Kino ouvert à l'écran, sur {place}. \
             L'utilisateur voit chaque modification aussitôt et peut l'annuler (Ctrl+Z) ; \
             rien n'est enregistré sur le disque sans lui (sauf la copie de récupération)."
        )
    }
}

/// Ce que contient `agent.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// Le fichier `agent.json` de l'utilisateur.
pub fn default_info_path() -> PathBuf {
    crate::log::local_dir().join("agent.json")
}

pub struct AgentServer {
    addr: SocketAddr,
    token: String,
    shared: Arc<Shared>,
    info_path: Option<PathBuf>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    /// Les fils des clients, attendus à l'arrêt du serveur.
    clients: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl AgentServer {
    /// Ouvre le serveur et écrit `info_path` (rien d'écrit sans chemin).
    pub fn start(
        session: Option<Handle>,
        effects: Arc<EffectRegistry>,
        gpu: Arc<Gpu>,
        skills: Vec<PathBuf>,
        info_path: Option<PathBuf>,
    ) -> Result<AgentServer, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("serveur des agents : {e}"))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let token = new_token()?;
        let shared = Arc::new(Shared { session: Mutex::new(session), effects, gpu, skills });
        let stop = Arc::new(AtomicBool::new(false));
        let clients: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let accept = {
            let (shared, stop, clients, token) =
                (Arc::clone(&shared), Arc::clone(&stop), Arc::clone(&clients), token.clone());
            std::thread::Builder::new()
                .name("kino-agents".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        let Ok(stream) = stream else { continue };
                        let (shared, token, stop) = (Arc::clone(&shared), token.clone(), Arc::clone(&stop));
                        let thread = std::thread::Builder::new()
                            .name("kino-agent".into())
                            .spawn(move || serve_client(stream, &token, shared, stop));
                        if let Ok(thread) = thread {
                            let mut clients = clients.lock().unwrap_or_else(|e| e.into_inner());
                            clients.retain(|t| !t.is_finished());
                            clients.push(thread);
                        }
                    }
                })
                .map_err(|e| e.to_string())?
        };
        let server = AgentServer { addr, token, shared, info_path, stop, accept: Some(accept), clients };
        server.write_info()?;
        tracing::info!("serveur des agents sur {}", server.addr);
        Ok(server)
    }

    fn info(&self) -> Info {
        Info { port: self.addr.port(), token: self.token.clone(), pid: std::process::id() }
    }

    fn write_info(&self) -> Result<(), String> {
        let Some(path) = &self.info_path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
        }
        // Écrit à côté puis renommé : un client ne lit jamais un fichier à moitié écrit.
        let partial = path.with_extension("json.partiel");
        let text = serde_json::to_vec_pretty(&self.info()).map_err(|e| e.to_string())?;
        std::fs::write(&partial, text).map_err(|e| format!("{} : {e}", partial.display()))?;
        std::fs::rename(&partial, path).map_err(|e| format!("{} : {e}", path.display()))
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// La session que voient les agents (appelé quand l'application change de projet).
    pub fn set_session(&self, session: Option<Handle>) {
        *self.shared.session.lock().unwrap_or_else(|e| e.into_inner()) = session;
    }

    /// Nombre de clients encore connectés.
    pub fn clients(&self) -> usize {
        self.clients.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|t| !t.is_finished()).count()
    }
}

impl Drop for AgentServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Réveille le fil qui attend une connexion.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        // Chaque client relit le drapeau d'arrêt entre deux attentes (voir `Reader`).
        let clients = std::mem::take(&mut *self.clients.lock().unwrap_or_else(|e| e.into_inner()));
        for thread in clients {
            let _ = thread.join();
        }
        // Le fichier n'est retiré que s'il est encore le nôtre (une autre
        // fenêtre de Kino a pu l'écrire depuis).
        if let Some(path) = &self.info_path {
            if Info::read(path).is_some_and(|info| info == self.info()) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("jeton du serveur des agents : {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Comparaison en temps constant : la durée ne dit rien du jeton.
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// La lecture d'un client : attend par petits bouts pour voir l'arrêt du
/// serveur (sous Windows, rien ne réveille une lecture bloquée sur un socket
/// sans le fermer), et abandonne passé `deadline`.
struct Reader {
    stream: TcpStream,
    stop: Arc<AtomicBool>,
    deadline: Option<Instant>,
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match self.stream.read(buf) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if self.stop.load(Ordering::SeqCst) {
                        return Ok(0);
                    }
                    if self.deadline.is_some_and(|d| Instant::now() > d) {
                        return Err(e);
                    }
                }
                other => return other,
            }
        }
    }
}

fn serve_client(stream: TcpStream, token: &str, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let Ok(mut output) = stream.try_clone() else { return };
    if stream.set_read_timeout(Some(POLL)).is_err() {
        return;
    }
    let deadline = Some(Instant::now() + TOKEN_TIMEOUT);
    let mut input = BufReader::new(Reader { stream, stop, deadline });
    let mut first = String::new();
    if input.read_line(&mut first).is_err() || !same_token(first.trim(), token) {
        let _ = writeln!(output, "{}", json!({"ok": false, "error": "jeton refusé"}));
        return;
    }
    input.get_mut().deadline = None;
    let backend = SessionBackend { shared };
    let project = backend.snapshot().and_then(|s| s.path).map(|p| p.display().to_string());
    if writeln!(output, "{}", json!({"ok": true, "project": project})).is_err() {
        return;
    }
    tracing::info!("agent connecté");
    let mut server = Server::new(backend);
    server.serve(input, output);
    tracing::info!("agent {} déconnecté", server.author());
}
