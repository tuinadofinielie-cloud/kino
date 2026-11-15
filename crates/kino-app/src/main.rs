//! `kino [projet.kino]` : ouvre la fenêtre de montage.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use kino_app::i18n::Lang;
use kino_app::{log, settings, theme, KinoApp};
use kino_core::Project;
use kino_session::{recovery_for, Options, Session};
use std::path::PathBuf;

fn main() -> eframe::Result {
    let _log = log::init();
    let gpu = match kino_render::Gpu::new() {
        Ok(gpu) => gpu,
        Err(e) => {
            tracing::error!("{e}");
            eprintln!("Kino : {e}");
            std::process::exit(1);
        }
    };
    tracing::info!("carte : {}", gpu.adapter());
    let gpu = std::sync::Arc::new(gpu);
    let (instance, adapter, device, queue) = gpu.handles();
    let project_path = std::env::args_os().nth(1).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kino")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting {
                instance,
                adapter,
                device,
                queue,
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "Kino",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            let session_options = Options {
                untitled_recovery: Some(log::local_dir().join("sans-titre.kino.recovery")),
                notify: Some(Box::new(move || ctx.request_repaint())),
                ..Options::default()
            };
            let (session, snapshot) = open(project_path, session_options)?;
            let render_state = cc.wgpu_render_state.clone();
            let app = KinoApp::new(session, snapshot, gpu, render_state, Lang::from_env())
                .with_thumb_cache(log::local_dir().join("cache").join("vignettes"))
                .with_settings(settings::default_path());
            Ok(Box::new(app))
        }),
    )
}

/// Le projet passé en argument, ou un projet vide.
fn open(
    path: Option<PathBuf>,
    options: Options,
) -> Result<(Session, kino_session::Snapshot), Box<dyn std::error::Error + Send + Sync>> {
    let Some(path) = path else {
        return Ok(Session::new(Project::new(""), None, options));
    };
    if let Some(recovery) = recovery_for(&path) {
        // La proposition de reprise arrive avec le menu Fichier (étape 3.9).
        tracing::warn!("fichier de récupération présent, non repris : {}", recovery.display());
    }
    Session::open(&path, options).map_err(|e| {
        tracing::error!("ouverture de {} impossible : {e}", path.display());
        format!("ouverture de {} impossible : {e}", path.display()).into()
    })
}
