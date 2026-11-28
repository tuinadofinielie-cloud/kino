//! `kino-mcp` : le serveur MCP de Kino en entrée/sortie standard.
//!
//! Si l'application Kino est ouverte (fichier `agent.json`, voir
//! `kino_agent::local`), il se branche dessus et recopie les lignes dans les
//! deux sens : l'agent travaille alors sur le projet affiché à l'écran. Sinon,
//! ou avec `--standalone`, il travaille seul sur le fichier `--project`. Tout
//! le protocole est dans `kino-agent`.

use kino_agent::local::{self, Connection};
use kino_agent::{skills, FileBackend, Server};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage : kino-mcp [--project fichier.kino] [--skills dossier] [--effects dossier]… \
                     [--standalone] [--agent-file agent.json]";

fn main() {
    let mut project: Option<PathBuf> = None;
    let mut skills_dir: Option<PathBuf> = None;
    let mut effect_dirs = Vec::new();
    let mut standalone = false;
    let mut agent_file: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--standalone" {
            standalone = true;
            continue;
        }
        match (arg.as_str(), args.next()) {
            ("--project", Some(v)) => project = Some(PathBuf::from(v)),
            ("--skills", Some(v)) => skills_dir = Some(PathBuf::from(v)),
            ("--effects", Some(v)) => effect_dirs.push(PathBuf::from(v)),
            ("--agent-file", Some(v)) => agent_file = Some(PathBuf::from(v)),
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        }
    }

    // stdout est réservé au protocole ; les messages humains vont sur stderr.
    if !standalone {
        let info = agent_file
            .or_else(|| std::env::var_os(local::ENV).map(PathBuf::from))
            .unwrap_or_else(local::default_info_path);
        match local::connect(&info) {
            Ok(connection) => match (&project, &connection.project) {
                (Some(wanted), open) if !open.as_deref().is_some_and(|open| local::same_file(wanted, open)) => {
                    eprintln!(
                        "kino-mcp : l'application a un autre projet ouvert ; travail seul sur {}",
                        wanted.display()
                    );
                }
                _ => {
                    eprintln!("kino-mcp : branché sur l'application Kino ouverte");
                    relay(connection);
                    return;
                }
            },
            Err(e) => eprintln!("kino-mcp : pas d'application Kino ({e}) ; travail seul sur le fichier"),
        }
    }

    let project = project.unwrap_or_else(|| PathBuf::from("project.kino"));
    let dirs: Vec<&Path> = effect_dirs.iter().map(PathBuf::as_path).collect();
    // Le dossier `skills` du projet (ou celui de `--skills`), puis celui de l'utilisateur.
    let global = skills::global_dir();
    let skill_dirs = match skills_dir {
        Some(path) => vec![
            skills::Dir { path, origin: skills::Origin::Project },
            skills::Dir { path: global, origin: skills::Origin::Global },
        ],
        None => skills::dirs(Some(&project), Some(&global)),
    };
    let backend = match FileBackend::open(&project, skill_dirs, &dirs) {
        Ok(backend) => backend.with_user_effects(kino_agent::effects::user_dir()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let (_, problems) = kino_agent::Backend::effects(&backend);
    for problem in &problems {
        eprintln!("{problem}");
    }
    for problem in kino_agent::system_ai().1 {
        eprintln!("{problem}");
    }
    Server::new(backend)
        .with_presets_dir(kino_agent::presets::user_dir())
        .with_effect_presets_dir(kino_agent::effect_presets::user_dir())
        .with_ai_source(Box::new(|| kino_agent::system_ai().0))
        .serve(io::stdin().lock(), io::stdout());
}

/// Recopie stdin → application et application → stdout, ligne par ligne,
/// jusqu'à ce que l'un des deux côtés se ferme.
fn relay(connection: Connection) {
    let Connection { mut input, output, .. } = connection;
    let mut to_app = output;
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(mut line) = line else { break };
            line.push('\n');
            if to_app.write_all(line.as_bytes()).is_err() {
                break;
            }
        }
        // L'agent a fini : l'application ferme sa connexion, la boucle d'en bas s'arrête.
        let _ = to_app.shutdown(std::net::Shutdown::Write);
    });
    let mut stdout = io::stdout().lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if stdout.write_all(line.as_bytes()).and_then(|_| stdout.flush()).is_err() {
                    break;
                }
            }
        }
    }
    // Le fil de stdin peut rester bloqué en lecture : on sort sans l'attendre.
    std::process::exit(0);
}
