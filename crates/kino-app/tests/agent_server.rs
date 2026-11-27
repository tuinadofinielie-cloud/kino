//! Le serveur local des agents, avec un faux client TCP : le jeton, le fichier
//! `agent.json`, les outils MCP sur le projet ouvert (vus aussitôt par
//! l'interface, au nom de l'agent), et le changement de projet.

mod common;

use common::gpu;
use eframe::egui;
use egui_kittest::Harness;
use kino_app::agent_server::Info;
use kino_app::app::Next;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::Project;
use kino_session::{Options, Session};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agents").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn app(info: &Path) -> KinoApp {
    let (session, snapshot) = Session::new(Project::new("agents"), None, Options::default());
    KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_agent_server(Some(info.to_path_buf()))
}

fn harness(info: &Path) -> Harness<'static, KinoApp> {
    let (instance, adapter, device, queue) = gpu().handles();
    Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app(info))
}

/// Fait tourner l'interface (elle lit les événements de la session) jusqu'à `done`.
fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    // Large : le rendu logiciel de l'intégration continue est lent.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
}

struct Client {
    input: BufReader<TcpStream>,
    output: TcpStream,
    next: u64,
}

impl Client {
    /// Se connecte avec `token` ; renvoie la ligne de bienvenue.
    fn connect(info: &Info, token: &str) -> (Client, Value) {
        let output = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        output.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut client = Client { input: BufReader::new(output.try_clone().unwrap()), output, next: 1 };
        writeln!(client.output, "{token}").unwrap();
        let hello = client.line().expect("ligne de bienvenue");
        (client, hello)
    }

    fn line(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&line).unwrap()),
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        writeln!(self.output, "{}", json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap();
        let reply = self.line().expect("réponse");
        assert_eq!(reply["id"], json!(id));
        reply
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let reply = self.request("tools/call", json!({ "name": name, "arguments": args }));
        let text = reply["result"]["content"][0]["text"].as_str().unwrap().to_owned();
        if reply["result"]["isError"] == json!(true) {
            Err(text)
        } else {
            Ok(serde_json::from_str(&text).unwrap())
        }
    }
}

fn tracks(app: &KinoApp) -> usize {
    app.snapshot().project.main().tracks.len()
}

#[test]
fn the_server_writes_its_file_refuses_a_wrong_token_and_cleans_up() {
    let dir = dir("jeton");
    let info_path = dir.join("agent.json");
    let app = app(&info_path);
    let info = Info::read(&info_path).expect("agent.json écrit");
    let server = app.agent_server().unwrap();
    assert_eq!(info.port, server.port());
    assert_eq!(info.token, server.token());
    assert_eq!(info.token.len(), 64);
    assert_eq!(info.pid, std::process::id());

    let (mut client, hello) = Client::connect(&info, "mauvais-jeton");
    assert_eq!(hello, json!({ "ok": false, "error": "jeton refusé" }));
    assert!(client.line().is_none(), "connexion fermée après un refus");

    // Un client resté connecté n'empêche pas l'arrêt.
    let (mut connected, hello) = Client::connect(&info, &info.token);
    assert_eq!(hello["ok"], true);
    let t = Instant::now();
    drop(app);
    assert!(t.elapsed() < Duration::from_secs(5), "arrêt trop lent : {:?}", t.elapsed());
    assert!(!info_path.exists(), "agent.json retiré à la fermeture");
    assert!(connected.line().is_none(), "connexion fermée à l'arrêt");
}

#[test]
fn an_agent_edits_the_open_project_and_the_interface_sees_it() {
    let dir = dir("outils");
    let info_path = dir.join("agent.json");
    let mut harness = harness(&info_path);
    let info = Info::read(&info_path).unwrap();
    let (mut client, hello) = Client::connect(&info, &info.token);
    assert_eq!(hello, json!({ "ok": true, "project": null }));

    let init = client.request("initialize", json!({ "clientInfo": { "name": "agent-de-test" } }));
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("Mode application"), "{instructions}");

    let created = client.call("add_track", json!({ "kind": "video" })).unwrap();
    assert_eq!(created["ok"], true);
    // La réponse arrive après l'instantané : l'agent relit tout de suite le projet à jour.
    let project = client.call("get_project", json!({})).unwrap();
    assert_eq!(project["project"]["sequences"][0]["tracks"].as_array().unwrap().len(), 1);
    until(&mut harness, "piste ajoutée par l'agent", |app| tracks(app) == 1);
    let history = &harness.state().snapshot().history;
    assert_eq!(history.done.len(), 1);
    assert_eq!(history.done[0].author, "agent-de-test");

    // Un geste de l'interface, puis l'agent annule : c'est la dernière étape qui part.
    harness.state_mut().apply(vec![kino_core::Command::AddTrack {
        sequence_id: None,
        kind: kino_core::TrackKind::Audio,
        name: None,
    }]);
    until(&mut harness, "piste ajoutée par l'interface", |app| tracks(app) == 2);
    let history = client.call("get_history", json!({})).unwrap();
    assert_eq!(history["done"].as_array().unwrap().len(), 2, "{history}");
    client.call("undo", json!({})).unwrap();
    until(&mut harness, "annulation par l'agent", |app| tracks(app) == 1);
    client.call("redo", json!({})).unwrap();
    until(&mut harness, "rétablissement par l'agent", |app| tracks(app) == 2);

    // Une commande refusée : message lisible, rien ne change.
    let err = client.call("remove_track", json!({ "track_id": "inconnu" })).unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(
        client.call("get_project", json!({})).unwrap()["project"]["sequences"][0]["tracks"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn after_opening_another_project_the_agent_works_on_it() {
    let dir = dir("changement");
    let info_path = dir.join("agent.json");
    let mut harness = harness(&info_path);
    let ctx = egui::Context::default();
    let info = Info::read(&info_path).unwrap();
    let (mut client, _) = Client::connect(&info, &info.token);
    client.call("add_track", json!({ "kind": "video" })).unwrap();
    until(&mut harness, "piste de l'agent", |app| tracks(app) == 1);

    // Projet enregistré (pas de question), puis nouveau projet.
    let path = dir.join("premier.kino");
    harness.state_mut().save_as_path(path.clone());
    until(&mut harness, "enregistrement", |app| !app.snapshot().dirty);
    harness.state_mut().request(Next::New, &ctx);
    until(&mut harness, "nouveau projet", |app| app.snapshot().path.is_none());

    let project = client.call("get_project", json!({})).unwrap();
    assert_eq!(project["project"]["sequences"][0]["tracks"].as_array().unwrap().len(), 0);
    client.call("add_track", json!({ "kind": "audio" })).unwrap();
    until(&mut harness, "piste dans le nouveau projet", |app| tracks(app) == 1);
    // L'ancien fichier n'a pas bougé.
    assert_eq!(kino_core::Editor::load(&path).unwrap().project().main().tracks.len(), 1);

    // Un nouveau client voit le nom du projet dans sa bienvenue une fois enregistré.
    let second = dir.join("second.kino");
    harness.state_mut().save_as_path(second.clone());
    until(&mut harness, "second enregistrement", |app| app.snapshot().path.is_some() && !app.snapshot().dirty);
    let (_, hello) = Client::connect(&info, &info.token);
    let shown = std::path::absolute(&second).unwrap().display().to_string();
    assert_eq!(hello["project"], json!(shown));
}

#[test]
fn an_agent_sees_and_moves_the_playhead_and_the_selection() {
    let dir = dir("voir");
    let info_path = dir.join("agent.json");
    let mut harness = harness(&info_path);
    let info = Info::read(&info_path).unwrap();
    let (mut client, _) = Client::connect(&info, &info.token);
    let track = client.call("add_track", json!({ "kind": "video" })).unwrap()["created_ids"][0].clone();
    let clip = |client: &mut Client, start: f64| {
        let args = json!({ "track_id": track, "generator": "solid", "start": start, "duration": 2.0 });
        client.call("add_clip", args).unwrap()["created_ids"][0].as_u64().unwrap()
    };
    let (first, second) = (clip(&mut client, 0.0), clip(&mut client, 2.0));
    until(&mut harness, "clips de l'agent", |app| {
        app.snapshot().project.main().tracks.first().is_some_and(|t| t.clips.len() == 2)
    });

    // L'utilisateur clique : l'agent le voit.
    harness.state_mut().viewer_mut().playhead = kino_core::Time::from_secs(1.0);
    harness.state_mut().timeline_mut().set_selection([second]);
    harness.step();
    let playhead = client.call("get_playhead", json!({})).unwrap();
    assert_eq!(playhead, json!({ "time": 1.0, "frame": 30, "playing": false }));
    assert_eq!(client.call("get_selection", json!({})).unwrap(), json!({ "clip_ids": [second] }));

    // L'agent montre : l'interface suit, et il relit tout de suite ce qu'il a demandé.
    let moved = client.call("set_playhead", json!({ "time": 2.51 })).unwrap();
    assert_eq!(moved["frame"], 75, "aligné sur l'image la plus proche : {moved}");
    assert_eq!(client.call("get_playhead", json!({})).unwrap()["frame"], 75);
    client.call("select_clips", json!({ "clip_ids": [first, second] })).unwrap();
    assert_eq!(client.call("get_selection", json!({})).unwrap()["clip_ids"], json!([first, second]));
    until(&mut harness, "tête de lecture déplacée", |app| app.viewer().playhead == kino_core::Time::from_secs(2.5));
    until(&mut harness, "clips choisis", |app| app.timeline().selection().len() == 2);
    // Au-delà de la fin : ramené à la fin de la séquence.
    assert_eq!(client.call("set_playhead", json!({ "time": 99.0 })).unwrap()["time"], 4.0);

    let err = client.call("select_clips", json!({ "clip_ids": [first, 424242] })).unwrap_err();
    assert_eq!(err, "clip 424242 introuvable dans la séquence principale");
    harness.step();
    assert_eq!(harness.state().timeline().selection().len(), 2, "rien n'a changé après un refus");
    // Aucune étape d'annulation pour avoir regardé.
    assert_eq!(harness.state().snapshot().history.done.len(), 3);
}

#[test]
fn an_effect_created_by_an_agent_is_used_by_the_open_application() {
    let dir = dir("effet");
    let info_path = dir.join("agent.json");
    let (session, snapshot) = Session::new(Project::new("agents"), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr)
        .with_gpu_label("carte de test")
        .with_effects_dir(dir.join("effets"))
        .with_agent_server(Some(info_path.clone()));
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    let info = Info::read(&info_path).unwrap();
    let (mut client, _) = Client::connect(&info, &info.token);

    let track = client.call("add_track", json!({ "kind": "video" })).unwrap()["created_ids"][0].clone();
    let args = json!({ "track_id": track, "generator": "solid", "start": 0.0, "duration": 2.0 });
    let clip = client.call("add_clip", args).unwrap()["created_ids"][0].as_u64().unwrap();
    let shader = "@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) { return; }
    textureStore(dst, vec2<i32>(id.xy), params.tint);
}
";
    let manifest = json!({ "label": "Peinture rouge", "description": "Peint l'image.",
        "params": [ { "name": "tint", "type": "color", "default": { "r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0 } } ] });
    let created = client.call("create_effect", json!({ "name": "peinture", "manifest": manifest, "shader": shader }));
    assert_eq!(created.unwrap()["replaced"], false);
    assert!(harness.state().effects().get("peinture").is_some(), "dans le registre de l'application, sans redémarrer");
    client.call("add_effect", json!({ "clip_id": clip, "kind": "peinture" })).unwrap();
    client.call("set_playhead", json!({ "time": 1.0 })).unwrap();
    client.call("select_clips", json!({ "clip_ids": [clip] })).unwrap();
    until(&mut harness, "effet sur le clip", |app| {
        app.snapshot().project.main().tracks.first().and_then(|t| t.clips.first()).is_some_and(|c| c.effects.len() == 1)
    });
    // L'inspecteur le montre sous son nom, et la visionneuse le rend : on attend l'image de ce projet-là, à
    // cet instant-là (un temps fixe ne suffisait pas au rendu logiciel lent de l'intégration continue).
    until(&mut harness, "image avec l'effet", |app| {
        app.viewer().shown().is_some_and(|s| {
            std::sync::Arc::ptr_eq(&s.job.project, &app.snapshot().project) && s.job.at == app.viewer().playhead
        })
    });
    for _ in 0..3 {
        harness.step();
    }
    use egui_kittest::kittest::Queryable;
    harness.get_by_label("Peinture rouge");
    harness.snapshot_options("effet_agent", &common::snapshot_options().threshold(1.0).max_failed_pixels(400));
}
