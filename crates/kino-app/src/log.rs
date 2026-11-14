//! Journal dans un fichier (principe 8) et dossiers de l'application.

use std::path::PathBuf;
use tracing_appender::non_blocking::WorkerGuard;

/// `%LOCALAPPDATA%\Kino` : journal, cache, récupération des projets sans nom.
/// Tout y est supprimable sans perdre de travail enregistré.
pub fn local_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kino")
}

/// Ouvre le journal `logs/kino.log.AAAA-MM-JJ` (un fichier par jour). Les
/// paniques y sont aussi écrites. À garder vivant jusqu'à la fin du programme :
/// le rendre vide les dernières lignes.
pub fn init() -> Option<WorkerGuard> {
    let dir = local_dir().join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    let (writer, guard) = tracing_appender::non_blocking(tracing_appender::rolling::daily(&dir, "kino.log"));
    use tracing_subscriber::prelude::*;
    // Les messages du chargeur Vulkan (couches absentes du registre…) passent
    // par wgpu_hal à tous les niveaux sans être des erreurs de Kino : écartés.
    let filter = tracing_subscriber::filter::Targets::new()
        .with_default(tracing::Level::INFO)
        .with_target("wgpu_hal", tracing_subscriber::filter::LevelFilter::OFF)
        .with_target("wgpu_core", tracing::Level::WARN)
        .with_target("naga", tracing::Level::WARN);
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(writer).with_ansi(false))
        .with(filter)
        .init();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panique : {info}");
        default_hook(info);
    }));
    tracing::info!("Kino {} démarre", env!("CARGO_PKG_VERSION"));
    Some(guard)
}
