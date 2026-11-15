//! `kino-mcp` : le serveur MCP de Kino en entrée/sortie standard.
//!
//! Tout le protocole est dans `kino-agent` ; ici, seulement les arguments et
//! la boucle stdio sur un projet en fichier.

use kino_agent::{FileBackend, Server};
use std::io;
use std::path::{Path, PathBuf};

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
    let dirs: Vec<&Path> = effect_dirs.iter().map(PathBuf::as_path).collect();
    let backend = match FileBackend::open(&project_path, &skills_dir, &dirs) {
        Ok(backend) => backend,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let (_, problems) = kino_agent::Backend::effects(&backend);
    for problem in &problems {
        eprintln!("{problem}");
    }
    // stdout est réservé au protocole ; les messages humains vont sur stderr.
    Server::new(backend).serve(io::stdin().lock(), io::stdout());
}
