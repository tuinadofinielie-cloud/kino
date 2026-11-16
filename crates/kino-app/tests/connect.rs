//! « Brancher Kino » : la configuration MCP de chaque agent, calculée puis
//! écrite seulement sur demande, sans perdre ce que le fichier contenait.

mod common;

use common::gpu;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::actions::Action;
use kino_app::connect::{apply, plan, Agent, Places};
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::Project;
use kino_session::{Options, Session};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-brancher").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn places(dir: &Path, saved: bool) -> Places {
    let mcp = dir.join("bin").join("kino-mcp.exe");
    std::fs::create_dir_all(mcp.parent().unwrap()).unwrap();
    std::fs::write(&mcp, b"").unwrap();
    Places {
        project_dir: saved.then(|| dir.join("films")),
        project_file: saved.then(|| dir.join("films").join("vacances.kino")),
        home: Some(dir.join("maison")),
        kino_mcp: mcp,
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_agent_follows_the_program_of_the_terminal() {
    assert_eq!(Agent::for_command("claude"), Some(Agent::ClaudeCode));
    assert_eq!(Agent::for_command("C:\\outils\\Codex.exe"), Some(Agent::Codex));
    assert_eq!(Agent::for_command("gemini.cmd"), Some(Agent::GeminiCli));
    assert_eq!(Agent::for_command("powershell.exe"), None);
}

#[test]
fn claude_code_gets_a_project_mcp_json_that_keeps_other_servers() {
    let dir = dir("claude");
    let p = places(&dir, true);
    let mcp = dir.join("films").join(".mcp.json");
    std::fs::create_dir_all(mcp.parent().unwrap()).unwrap();
    let original = r#"{ "mcpServers": { "autre": { "command": "autre.exe" } }, "x": 1 }"#;
    std::fs::write(&mcp, original).unwrap();

    let planned = plan(Agent::ClaudeCode, &p).unwrap();
    assert_eq!(planned.path, mcp);
    assert!(planned.existed && !planned.unchanged);
    assert_eq!(std::fs::read_to_string(&mcp).unwrap(), original, "rien n'est écrit avant apply");
    apply(&planned).unwrap();

    let written = read_json(&mcp);
    assert_eq!(written["mcpServers"]["autre"], json!({ "command": "autre.exe" }), "l'autre serveur reste");
    assert_eq!(written["x"], 1);
    let kino = &written["mcpServers"]["kino"];
    assert_eq!(kino["command"], json!(p.kino_mcp.display().to_string()));
    assert_eq!(kino["args"], json!(["--project", p.project_file.as_ref().unwrap().display().to_string()]));
    assert!(plan(Agent::ClaudeCode, &p).unwrap().unchanged, "une deuxième fois : rien à changer");
}

#[test]
fn an_unsaved_project_or_a_broken_file_is_refused_without_writing() {
    let dir = dir("refus");
    let err = plan(Agent::ClaudeCode, &places(&dir, false)).unwrap_err();
    assert!(err.contains("enregistre d'abord"), "{err}");

    let p = places(&dir, true);
    let mcp = dir.join("films").join(".mcp.json");
    std::fs::create_dir_all(mcp.parent().unwrap()).unwrap();
    std::fs::write(&mcp, "{ pas du json").unwrap();
    let err = plan(Agent::ClaudeCode, &p).unwrap_err();
    assert!(err.contains("JSON valide"), "{err}");
    assert_eq!(std::fs::read_to_string(&mcp).unwrap(), "{ pas du json");

    // kino-mcp absent : on écrit quand même, mais on le dit.
    let mut p = places(&dir, true);
    p.kino_mcp = dir.join("absent").join("kino-mcp.exe");
    std::fs::remove_file(&mcp).unwrap();
    let planned = plan(Agent::ClaudeCode, &p).unwrap();
    assert!(planned.warnings.iter().any(|w| w.contains("n'existe pas")), "{:?}", planned.warnings);
}

#[test]
fn gemini_cli_gets_its_settings_json_and_keeps_its_settings() {
    let dir = dir("gemini");
    let p = places(&dir, true);
    let settings = dir.join("films").join(".gemini").join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, r#"{ "theme": "sombre" }"#).unwrap();
    apply(&plan(Agent::GeminiCli, &p).unwrap()).unwrap();
    let written = read_json(&settings);
    assert_eq!(written["theme"], "sombre");
    assert_eq!(written["mcpServers"]["kino"]["command"], json!(p.kino_mcp.display().to_string()));
}

#[test]
fn codex_gets_its_toml_section_replaced_and_the_rest_kept() {
    let dir = dir("codex");
    let p = places(&dir, true);
    let config = dir.join("maison").join(".codex").join("config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let before = "model = \"o3\"\n\n[mcp_servers.autre]\ncommand = \"autre\"\n\n[mcp_servers.kino]\ncommand = \"ancien\"\n\n[mcp_servers.kino.env]\nA = \"1\"\n\n[profils]\nx = 2\n";
    std::fs::write(&config, before).unwrap();
    let planned = plan(Agent::Codex, &p).unwrap();
    assert!(planned.warnings.iter().any(|w| w.contains("tous ses projets")));
    apply(&planned).unwrap();
    let after = std::fs::read_to_string(&config).unwrap();
    let escaped = p.kino_mcp.display().to_string().replace('\\', "\\\\");
    let expected = format!(
        "model = \"o3\"\n\n[mcp_servers.autre]\ncommand = \"autre\"\n\n[mcp_servers.kino]\ncommand = \"{escaped}\"\nargs = [\"--project\", \"{}\"]\n\n[profils]\nx = 2\n",
        p.project_file.as_ref().unwrap().display().to_string().replace('\\', "\\\\")
    );
    assert_eq!(after, expected);
    assert!(plan(Agent::Codex, &p).unwrap().unchanged);

    // Fichier neuf : seulement la section.
    std::fs::remove_file(&config).unwrap();
    let fresh = plan(Agent::Codex, &p).unwrap();
    assert!(!fresh.existed);
    assert!(fresh.content.starts_with("[mcp_servers.kino]\ncommand = "), "{}", fresh.content);
}

#[test]
fn the_window_shows_the_plan_and_writes_only_on_click() {
    let dir = dir("fenetre");
    let project = dir.join("film.kino");
    kino_core::Editor::new(Project::new("film")).save(&project).unwrap();
    let (session, snapshot) = Session::open(&project, Options::default()).unwrap();
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr);
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.run();
    harness.state_mut().run(Action::ConnectAgent, &egui::Context::default());
    harness.run();
    harness.get_by_label("Claude Code");
    harness.get_by_label("Nouveau fichier.");
    let mcp = dir.join(".mcp.json");
    assert!(!mcp.exists(), "rien d'écrit à l'ouverture");
    harness.get_by_label("Écrire").click();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !mcp.exists() {
        assert!(Instant::now() < deadline, ".mcp.json pas écrit");
        harness.step();
    }
    harness.run();
    harness.get_by_label("Écrit. Relance l'agent pour qu'il voie Kino.");
    harness.get_by_label("Déjà branché : rien à changer.");
    assert!(read_json(&mcp)["mcpServers"]["kino"]["args"][1].as_str().unwrap().ends_with("film.kino"));
}
