//! De bout en bout : l'application ouverte (sans fenêtre), `kino-mcp` lancé
//! comme par un agent, et un client MCP sur son entrée/sortie standard. Les
//! commandes de l'agent changent la timeline affichée ; Ctrl+Z les annule.

use eframe::egui;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::Project;
use kino_session::{Options, Session};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn gpu() -> Arc<kino_render::Gpu> {
    static GPU: OnceLock<Arc<kino_render::Gpu>> = OnceLock::new();
    Arc::clone(GPU.get_or_init(|| Arc::new(kino_render::Gpu::new().expect("le rendu a besoin d'une carte graphique"))))
}

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-mcp-relais").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn harness(info: &Path) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(Project::new("relais"), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_agent_server(Some(info.to_path_buf()));
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app)
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
}

fn tracks(app: &KinoApp) -> usize {
    app.snapshot().project.main().tracks.len()
}

/// `kino-mcp` lancé comme par un agent, avec un client MCP minimal.
struct Agent {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Agent {
    fn start(args: &[&std::ffi::OsStr]) -> Agent {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kino-mcp"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Agent { child, stdin, stdout, next: 1 }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e} : {line:?}"));
        assert_eq!(reply["id"], json!(id));
        reply
    }

    fn initialize(&mut self, name: &str) -> String {
        let init =
            self.request("initialize", json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": name } }));
        init["result"]["instructions"].as_str().unwrap().to_owned()
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        let reply = self.request("tools/call", json!({ "name": name, "arguments": args }));
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn project_tracks(&mut self) -> usize {
        self.call("get_project", json!({}))["project"]["sequences"][0]["tracks"].as_array().unwrap().len()
    }

    /// Attend la fin du processus (au plus 10 s) ; vrai s'il s'est arrêté proprement.
    fn wait(mut self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.success();
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("kino-mcp ne s'arrête pas");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn an_agent_through_kino_mcp_edits_the_open_application_and_ctrl_z_undoes_it() {
    let dir = dir("bout-en-bout");
    let info = dir.join("agent.json");
    let mut harness = harness(&info);
    let mut agent = Agent::start(&["--agent-file".as_ref(), info.as_os_str()]);
    let instructions = agent.initialize("essai-relais");
    assert!(instructions.contains("Mode application"), "{instructions}");

    agent.call("add_track", json!({ "kind": "video" }));
    until(&mut harness, "piste de l'agent dans l'interface", |app| tracks(app) == 1);
    assert_eq!(harness.state().snapshot().history.done[0].author, "essai-relais");

    // Elix annule au clavier : l'agent le voit.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    until(&mut harness, "Ctrl+Z", |app| tracks(app) == 0);
    assert_eq!(agent.project_tracks(), 0);

    // L'agent ferme son entrée : kino-mcp s'arrête proprement, l'application continue.
    agent.stdin = None;
    assert!(agent.wait(), "fin propre quand l'entrée se ferme");
    until(&mut harness, "client parti", |app| app.agent_server().unwrap().clients() == 0);
}

#[test]
fn kino_mcp_works_alone_when_another_project_is_asked_for_or_when_forced() {
    let dir = dir("autonome");
    let info = dir.join("agent.json");
    let mut harness = harness(&info);
    let other = dir.join("autre.kino");

    // L'application a un projet sans titre : un autre fichier demandé, donc travail seul dessus.
    let mut agent = Agent::start(&["--agent-file".as_ref(), info.as_os_str(), "--project".as_ref(), other.as_os_str()]);
    assert!(agent.initialize("seul").contains("Mode autonome"));
    agent.call("add_track", json!({ "kind": "video" }));
    agent.stdin = None;
    assert!(agent.wait());
    assert_eq!(kino_core::Editor::load(&other).unwrap().project().main().tracks.len(), 1);
    harness.step();
    assert_eq!(tracks(harness.state()), 0, "l'application n'a pas bougé");

    // Le projet enregistré par l'application, demandé sous une autre casse : c'est le même, donc branché.
    let saved = dir.join("Film.kino");
    harness.state_mut().save_as_path(saved.clone());
    until(&mut harness, "enregistrement", |app| app.snapshot().path.is_some() && !app.snapshot().dirty);
    let asked = dir.join(if cfg!(windows) { "film.kino" } else { "Film.kino" });
    let mut agent = Agent::start(&["--agent-file".as_ref(), info.as_os_str(), "--project".as_ref(), asked.as_os_str()]);
    assert!(agent.initialize("branche").contains("Mode application"));
    agent.call("add_track", json!({ "kind": "audio" }));
    until(&mut harness, "piste de l'agent branché", |app| tracks(app) == 1);

    // --standalone : seul, même sur le projet ouvert dans l'application.
    let mut forced = Agent::start(&[
        "--agent-file".as_ref(),
        info.as_os_str(),
        "--project".as_ref(),
        dir.join("force.kino").as_os_str(),
        "--standalone".as_ref(),
    ]);
    assert!(forced.initialize("force").contains("Mode autonome"));
    forced.stdin = None;
    assert!(forced.wait());

    // L'application se ferme : le relais s'arrête aussi.
    drop(harness);
    assert!(agent.wait(), "fin propre quand l'application se ferme");
}
