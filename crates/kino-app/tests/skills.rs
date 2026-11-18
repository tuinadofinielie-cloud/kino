//! La fenêtre Skills : les skills du projet et les globaux, lus, modifiés,
//! enregistrés, créés depuis le modèle ; et les agents branchés sur
//! l'application voient ceux du projet ouvert.

mod common;

use common::{gpu, scratch};
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use kino_app::actions::Action;
use kino_app::agent_server::Info;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::{Editor, Project};
use kino_session::{Options, Session};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Places {
    project: PathBuf,
    local: PathBuf,
    global: PathBuf,
}

/// Un projet enregistré dans `films/` avec deux skills, et deux skills globaux.
fn places(name: &str) -> Places {
    let root = scratch(name);
    let project = root.join("films").join("vacances.kino");
    let local = root.join("films").join("skills");
    let global = root.join("global");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&global).unwrap();
    Editor::new(Project::new("vacances")).save(&project).unwrap();
    std::fs::write(local.join("interview.md"), "# Interview\n\nPlans longs, pas de musique.\n").unwrap();
    std::fs::write(local.join("vlog.md"), "# Vlog (version du projet)\n").unwrap();
    std::fs::write(global.join("vlog.md"), "# Vlog (global)\n").unwrap();
    std::fs::write(global.join("clip-musical.md"), "# Clip musical\n\nCouper sur le temps.\n").unwrap();
    Places { project, local, global }
}

fn harness(places: &Places, agent: Option<PathBuf>) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::open(&places.project, Options::default()).unwrap();
    let mut app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr)
        .with_gpu_label("carte de test")
        .with_skills_dir(places.global.clone());
    if agent.is_some() {
        app = app.with_agent_server(agent);
    }
    build(app)
}

fn build(app: KinoApp) -> Harness<'static, KinoApp> {
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

fn steps(harness: &mut Harness<'_, KinoApp>, n: usize) {
    for _ in 0..n {
        harness.step();
    }
}

#[test]
fn the_window_lists_reads_saves_and_creates_skills() {
    let places = places("skills-fenetre");
    let mut harness = harness(&places, None);
    harness.state_mut().run(Action::Skills, &egui::Context::default());
    steps(&mut harness, 3);

    let names: Vec<(String, kino_agent::skills::Origin)> =
        harness.state().skills_window().list().iter().map(|s| (s.name.clone(), s.origin)).collect();
    use kino_agent::skills::Origin::{Global, Project};
    assert_eq!(
        names,
        [("clip-musical".to_owned(), Global), ("interview".to_owned(), Project), ("vlog".to_owned(), Project)]
    );

    // Un clic ouvre le skill ; le texte se modifie et s'enregistre dans son fichier.
    harness.get_by_label_contains("interview").click();
    steps(&mut harness, 3);
    harness.snapshot_options("skills", &SnapshotOptions::new().threshold(1.0).max_failed_pixels(400));
    let editing = harness.state().skills_window().editing.as_ref().expect("skill ouvert");
    assert_eq!(editing.path, places.local.join("interview.md"));
    harness.state_mut().skills_window_mut().editing.as_mut().unwrap().text.push_str("- Garder les silences.\n");
    steps(&mut harness, 2);
    // Avec des changements, les autres skills ne s'ouvrent pas (rien ne se perd).
    assert!(!harness.state_mut().skills_window_mut().select("vlog"));
    harness.get_by_label("Enregistrer").click();
    steps(&mut harness, 2);
    let saved = std::fs::read_to_string(places.local.join("interview.md")).unwrap();
    assert!(saved.ends_with("- Garder les silences.\n"), "{saved}");
    assert!(!harness.state().skills_window().editing.as_ref().unwrap().dirty());

    // Nouveau skill global depuis le modèle.
    {
        let window = harness.state_mut().skills_window_mut();
        window.new_name = "documentaire".into();
        window.new_in_project = false;
    }
    steps(&mut harness, 2);
    harness.get_by_label("Créer depuis le modèle").click();
    steps(&mut harness, 2);
    let created = places.global.join("documentaire.md");
    assert!(std::fs::read_to_string(&created).unwrap().starts_with("# documentaire\n"));
    let window = harness.state().skills_window();
    assert_eq!(window.editing.as_ref().unwrap().path, created);
    assert!(window.list().iter().any(|s| s.name == "documentaire"));
    assert_eq!(window.message, None);
}

#[test]
fn an_unsaved_project_creates_global_skills_only() {
    let places = places("skills-sans-projet");
    let (session, snapshot) = Session::new(Project::new(""), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_skills_dir(places.global.clone());
    let mut harness = build(app);
    harness.state_mut().run(Action::Skills, &egui::Context::default());
    steps(&mut harness, 2);
    let window = harness.state_mut().skills_window_mut();
    assert_eq!(window.list().len(), 2, "les globaux seuls");
    assert!(!window.new_in_project);
    window.new_in_project = true;
    window.new_name = "essai".into();
    assert!(window.create().is_err(), "pas de dossier de projet");
}

#[test]
fn agents_in_the_application_see_the_skills_of_the_open_project() {
    let places = places("skills-agents");
    let info_path = places.project.parent().unwrap().parent().unwrap().join("agent.json");
    let mut harness = harness(&places, Some(info_path.clone()));
    steps(&mut harness, 2);
    let info = Info::read(&info_path).unwrap();
    let stream = std::net::TcpStream::connect(("127.0.0.1", info.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut output = stream.try_clone().unwrap();
    let mut input = BufReader::new(stream);
    writeln!(output, "{}", info.token).unwrap();
    let mut line = String::new();
    input.read_line(&mut line).unwrap();

    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": { "name": "list_skills", "arguments": {} } });
    writeln!(output, "{request}").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let reply: Value = loop {
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        if value["id"] == json!(1) {
            break value;
        }
        assert!(Instant::now() < deadline);
    };
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    let listed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(
        listed["skills"],
        json!([
            { "name": "clip-musical", "summary": "Clip musical", "origin": "global" },
            { "name": "interview", "summary": "Interview", "origin": "project" },
            { "name": "vlog", "summary": "Vlog (version du projet)", "origin": "project" },
        ])
    );
}
