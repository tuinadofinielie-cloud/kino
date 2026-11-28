//! `kino [projet.kino]` : ouvre la fenêtre de montage.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use kino_app::app::SessionSetup;
use kino_app::i18n::Lang;
use kino_app::{log, settings, theme, KinoApp};
use kino_core::Project;
use kino_session::Session;
use std::path::PathBuf;
use std::sync::Arc;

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
            let setup = SessionSetup {
                untitled_recovery: Some(log::local_dir().join("sans-titre.kino.recovery")),
                notify: Some(Arc::new(move || ctx.request_repaint())),
            };
            // Un projet vide d'abord ; celui de la ligne de commande s'ouvre
            // ensuite comme par le menu (copie de récupération proposée, erreur
            // dans la barre d'état plutôt qu'un arrêt).
            let (session, snapshot) = Session::new(Project::new(""), None, setup.options());
            let render_state = cc.wgpu_render_state.clone();
            let (ai, ai_problems) = kino_agent::system_ai();
            let app = KinoApp::new(session, snapshot, gpu, render_state, Lang::from_env())
                .with_thumb_cache(log::local_dir().join("cache").join("vignettes"))
                .with_proxy_cache(log::local_dir().join("cache").join("proxys"))
                .with_settings(settings::default_path())
                .with_ai(ai, Some(kino_agent::kino_ai::default_config_path()), ai_problems)
                .with_session_setup(setup)
                .with_audio()
                .with_skills_dir(kino_agent::skills::global_dir())
                .with_effects_dir(kino_agent::effects::user_dir())
                .with_agent_server(Some(kino_app::agent_server::default_info_path()))
                .startup(project_path);
            Ok(Box::new(app))
        }),
    )
}
