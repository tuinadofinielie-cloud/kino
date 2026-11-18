//! Le temps d'un appel d'outil, par le relais et en mode autonome.
//!
//! ```text
//! cargo build --release -p kino-mcp
//! cargo run --release -p kino-mcp --example relais
//! ```
//!
//! L'application est ouverte sans fenêtre (comme dans les tests), avec son
//! serveur local ; `kino-mcp` est lancé comme par un agent et un client MCP
//! minimal lui parle sur son entrée/sortie standard. On chronomètre l'aller et
//! retour complet vu par l'agent (stdin → kino-mcp → TCP → application →
//! session → réponse). Même chose ensuite avec `kino-mcp --standalone` sur un
//! fichier, pour comparer. Résultats de référence : `docs/MESURES.md`. Sort en
//! erreur si la médiane d'un appel dépasse le budget.

use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::Project;
use kino_session::{Options, Session};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Un appel d'outil doit rester invisible à côté du temps de réflexion d'un agent.
const BUDGET: Duration = Duration::from_millis(50);
const TOURS: usize = 200;
const CLIPS: usize = 100;

struct Agent {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Agent {
    fn start(exe: &Path, args: &[&std::ffi::OsStr]) -> Agent {
        let mut child =
            Command::new(exe).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("kino-mcp");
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

    fn call(&mut self, name: &str, args: Value) -> Value {
        let reply = self.request("tools/call", json!({ "name": name, "arguments": args }));
        assert_eq!(reply["result"]["isError"], Value::Null, "{name} : {reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn stop(mut self) {
        self.stdin = None;
        let _ = self.child.wait();
    }
}

/// Une piste vidéo et `CLIPS` couleurs unies, en un lot (non chronométré).
fn fill(agent: &mut Agent) {
    let track = agent.call("add_track", json!({ "kind": "video" }))["created_ids"][0].clone();
    let commands: Vec<Value> = (0..CLIPS)
        .map(|i| {
            json!({ "type": "add_clip", "track_id": track, "generator": "solid", "start": i as f64, "duration": 1.0 })
        })
        .collect();
    agent.call("batch", json!({ "commands": commands }));
}

/// Médiane et 95e centile de `TOURS` appels (après dix de chauffe).
fn time(mut call: impl FnMut()) -> (Duration, Duration) {
    for _ in 0..10 {
        call();
    }
    let mut times: Vec<Duration> = (0..TOURS)
        .map(|_| {
            let start = Instant::now();
            call();
            start.elapsed()
        })
        .collect();
    times.sort();
    (times[TOURS / 2], times[TOURS * 95 / 100])
}

fn ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1000.0)
}

struct Row {
    mode: &'static str,
    what: &'static str,
    median: Duration,
    p95: Duration,
}

fn measure(agent: &mut Agent, mode: &'static str, app: bool, rows: &mut Vec<Row>) {
    let mut push = |what, (median, p95)| rows.push(Row { mode, what, median, p95 });
    push("ping (aller et retour seul)", time(|| assert!(agent.request("ping", json!({}))["result"].is_object())));
    if app {
        push("get_playhead", time(|| drop(agent.call("get_playhead", json!({})))));
    }
    push("timeline_summary (100 clips)", time(|| drop(agent.call("timeline_summary", json!({})))));
    push(
        "add_track puis undo (deux appels)",
        time(|| {
            agent.call("add_track", json!({ "kind": "audio" }));
            agent.call("undo", json!({}));
        }),
    );
}

fn main() {
    let exe = std::env::current_exe().unwrap();
    let bin = exe.parent().and_then(Path::parent).unwrap().join(format!("kino-mcp{}", std::env::consts::EXE_SUFFIX));
    if !bin.exists() {
        eprintln!("{} introuvable : lancer d'abord `cargo build --release -p kino-mcp`", bin.display());
        std::process::exit(2);
    }
    let dir: PathBuf = std::env::temp_dir().join("kino-mesure-relais");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let info = dir.join("agent.json");

    let gpu = Arc::new(kino_render::Gpu::new().expect("le rendu a besoin d'une carte graphique"));
    let (session, snapshot) = Session::new(Project::new("mesure"), None, Options::default());
    let app = KinoApp::new(session, snapshot, Arc::clone(&gpu), None, Lang::Fr).with_agent_server(Some(info.clone()));
    let (instance, adapter, device, queue) = gpu.handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.step();

    let mut rows = Vec::new();

    // Par le relais : le temps de démarrer kino-mcp jusqu'à la première réponse, puis les appels.
    let start = Instant::now();
    let mut agent = Agent::start(&bin, &["--agent-file".as_ref(), info.as_os_str()]);
    let init =
        agent.request("initialize", json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "mesure" } }));
    let connect = start.elapsed();
    assert!(init["result"]["instructions"].as_str().unwrap().contains("Mode application"), "{init}");
    fill(&mut agent);
    harness.step();
    measure(&mut agent, "relais", true, &mut rows);
    agent.stop();

    // Seul sur un fichier (le projet est enregistré après chaque changement).
    let file = dir.join("seul.kino");
    let start = Instant::now();
    let mut alone = Agent::start(
        &bin,
        &["--agent-file".as_ref(), info.as_os_str(), "--project".as_ref(), file.as_os_str(), "--standalone".as_ref()],
    );
    alone.request("initialize", json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "mesure" } }));
    let connect_alone = start.elapsed();
    fill(&mut alone);
    measure(&mut alone, "autonome", false, &mut rows);
    alone.stop();
    drop(harness);

    println!("| Mode | Appel | Médiane | 95e centile |");
    println!("|---|---|---|---|");
    println!("| relais | démarrer kino-mcp jusqu'à la réponse à initialize | {} | — |", ms(connect));
    println!("| autonome | démarrer kino-mcp jusqu'à la réponse à initialize | {} | — |", ms(connect_alone));
    let mut over = false;
    for row in &rows {
        println!("| {} | {} | {} | {} |", row.mode, row.what, ms(row.median), ms(row.p95));
        over |= row.median > BUDGET;
    }
    if over {
        eprintln!("budget dépassé : un appel médian au-delà de {}", ms(BUDGET));
        std::process::exit(1);
    }
}
