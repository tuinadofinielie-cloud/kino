//! Le protocole MCP de Kino, de bout en bout sur un projet en fichier :
//! initialisation, liste des outils, commandes, lots, annulation, skills,
//! effets, rendu, et les erreurs que l'agent doit pouvoir lire.

use kino_agent::{Backend, FileBackend, Server};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn server(dir: &Path) -> Server<FileBackend> {
    let backend = FileBackend::open(&dir.join("projet.kino"), &dir.join("skills"), &[]).unwrap();
    Server::new(backend)
}

fn request(server: &mut Server<FileBackend>, id: u64, method: &str, params: Value) -> Value {
    let reply = server.handle(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap();
    assert_eq!(reply["id"], json!(id));
    reply
}

/// Appelle un outil ; `Ok(résultat décodé)` ou `Err(message pour l'agent)`.
fn call(server: &mut Server<FileBackend>, name: &str, args: Value) -> Result<Value, String> {
    let reply = request(server, 1, "tools/call", json!({ "name": name, "arguments": args }));
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_owned();
    if result["isError"] == json!(true) {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

fn tracks(server: &Server<FileBackend>) -> usize {
    server.backend().project().main().tracks.len()
}

#[test]
fn initialize_names_the_author_and_lists_the_tools() {
    let dir = dir("init");
    let mut s = server(&dir);
    assert_eq!(s.author(), "agent");
    let reply = request(
        &mut s,
        7,
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code", "version": "2.0" } }),
    );
    assert_eq!(reply["result"]["serverInfo"]["name"], "kino");
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
    let instructions = reply["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("Mode autonome") && instructions.contains("projet.kino"), "{instructions}");
    assert_eq!(s.author(), "claude-code");

    let reply = request(&mut s, 8, "tools/list", json!({}));
    let names: Vec<&str> =
        reply["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in ["get_project", "batch", "undo", "redo", "add_clip", "render_frame", "export", "list_skills"] {
        assert!(names.contains(&expected), "outil {expected} absent : {names:?}");
    }
    // Chaque outil a une description et un schéma.
    for tool in reply["result"]["tools"].as_array().unwrap() {
        assert!(!tool["description"].as_str().unwrap_or("").is_empty(), "{tool}");
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
    }
}

#[test]
fn notifications_unknown_methods_and_bad_json() {
    let dir = dir("erreurs");
    let mut s = server(&dir);
    assert!(s.handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    let reply = request(&mut s, 3, "n_existe_pas", json!({}));
    assert_eq!(reply["error"]["code"], -32601);
    // Par la boucle de lignes : JSON invalide, ligne vide ignorée, ping.
    let input = "pas du json\n\n{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"ping\"}\n";
    let mut out = Vec::new();
    s.serve(input.as_bytes(), &mut out);
    let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["id"], 4);
    assert_eq!(lines[1]["result"], json!({}));
    assert!(call(&mut s, "outil_inconnu", json!({})).unwrap_err().contains("outil inconnu"));
}

#[test]
fn commands_change_the_project_and_the_file_and_undo_redo() {
    let dir = dir("commandes");
    let mut s = server(&dir);
    let created = call(&mut s, "add_track", json!({ "kind": "video" })).unwrap();
    assert_eq!(created["ok"], true);
    assert_eq!(created["created_ids"].as_array().unwrap().len(), 1);
    assert_eq!(tracks(&s), 1);
    // Enregistré aussitôt.
    let on_disk = kino_core::Editor::load(&dir.join("projet.kino")).unwrap();
    assert_eq!(on_disk.project().main().tracks.len(), 1);

    let project = call(&mut s, "get_project", json!({})).unwrap();
    assert_eq!(project["can_undo"], true);
    assert_eq!(project["project"]["sequences"][0]["tracks"].as_array().unwrap().len(), 1);

    call(&mut s, "undo", json!({})).unwrap();
    assert_eq!(tracks(&s), 0);
    assert_eq!(call(&mut s, "undo", json!({})).unwrap_err(), "rien à annuler");
    call(&mut s, "redo", json!({})).unwrap();
    assert_eq!(tracks(&s), 1);
    assert_eq!(call(&mut s, "redo", json!({})).unwrap_err(), "rien à rétablir");

    // Arguments invalides : message lisible, rien ne change.
    let err = call(&mut s, "add_track", json!({ "kind": "hologramme" })).unwrap_err();
    assert!(err.starts_with("arguments invalides"), "{err}");
    assert_eq!(tracks(&s), 1);
}

#[test]
fn a_batch_is_all_or_nothing_and_one_undo() {
    let dir = dir("lots");
    let mut s = server(&dir);
    let ok = call(
        &mut s,
        "batch",
        json!({ "commands": [ { "type": "add_track", "kind": "video" }, { "type": "add_track", "kind": "audio" } ] }),
    )
    .unwrap();
    assert_eq!(ok["created_ids"].as_array().unwrap().len(), 2);
    assert_eq!(tracks(&s), 2);
    call(&mut s, "undo", json!({})).unwrap();
    assert_eq!(tracks(&s), 0, "un seul undo pour le lot");

    let err = call(
        &mut s,
        "batch",
        json!({ "commands": [ { "type": "add_track", "kind": "video" }, { "type": "remove_track", "track_id": 999 } ] }),
    )
    .unwrap_err();
    assert!(err.contains("commande n°2"), "{err}");
    assert_eq!(tracks(&s), 0, "rien d'appliqué");
    let err = call(&mut s, "batch", json!({ "commands": [ { "type": "inconnue" } ] })).unwrap_err();
    assert!(err.contains("commande n°1 invalide"), "{err}");
}

#[test]
fn effects_are_listed_and_checked() {
    let dir = dir("effets");
    let mut s = server(&dir);
    let listed = call(&mut s, "list_effects", json!({})).unwrap();
    let names: Vec<&str> = listed["effects"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"gaussian_blur") || names.len() >= 10, "{names:?}");
    let track = call(&mut s, "add_track", json!({ "kind": "video" })).unwrap()["created_ids"][0].clone();
    let clip =
        call(&mut s, "add_clip", json!({ "track_id": track, "generator": "solid", "start": 0.0, "duration": 2.0 }))
            .unwrap()["created_ids"][0]
            .clone();
    let err = call(&mut s, "add_effect", json!({ "clip_id": clip, "kind": "n_existe_pas" })).unwrap_err();
    assert!(err.contains("n_existe_pas"), "{err}");
}

#[test]
fn skills_are_listed_and_read_but_never_outside_their_folder() {
    let dir = dir("skills");
    std::fs::create_dir_all(dir.join("skills")).unwrap();
    std::fs::write(dir.join("skills").join("montage-rapide.md"), "# Monter vite\n\nCouper sur le temps.").unwrap();
    std::fs::write(dir.join("secret.md"), "à ne pas lire").unwrap();
    let mut s = server(&dir);
    let listed = call(&mut s, "list_skills", json!({})).unwrap();
    assert_eq!(listed["skills"], json!([{ "name": "montage-rapide", "summary": "Monter vite" }]));
    let read = call(&mut s, "read_skill", json!({ "name": "montage-rapide" })).unwrap();
    assert!(read["content"].as_str().unwrap().contains("Couper sur le temps"));
    assert_eq!(call(&mut s, "read_skill", json!({ "name": "../secret" })).unwrap_err(), "nom de skill invalide");
    assert!(call(&mut s, "read_skill", json!({ "name": "absent" })).unwrap_err().contains("introuvable"));
}

#[test]
fn render_frame_writes_a_png_of_the_sequence() {
    let dir = dir("rendu");
    let mut s = server(&dir);
    let track = call(&mut s, "add_track", json!({ "kind": "video" })).unwrap()["created_ids"][0].clone();
    call(&mut s, "add_clip", json!({ "track_id": track, "generator": "solid", "start": 0.0, "duration": 2.0 }))
        .unwrap();
    let png = dir.join("image.png");
    let out = call(&mut s, "render_frame", json!({ "time": 1.0, "scale": 0.25, "path": png })).unwrap();
    assert_eq!(out["width"], 480);
    assert!(png.exists());
    assert!(call(&mut s, "render_frame", json!({ "time": 1.0, "path": dir.join("x.jpg") }))
        .unwrap_err()
        .contains(".png"));
    assert!(call(&mut s, "render_frame", json!({ "time": -1.0 })).unwrap_err().contains("positif"));
}

#[test]
fn the_history_names_the_agent_that_made_each_step() {
    let dir = dir("historique");
    let mut s = server(&dir);
    request(&mut s, 1, "initialize", json!({ "clientInfo": { "name": "codex" } }));
    call(&mut s, "add_track", json!({ "kind": "video" })).unwrap();
    call(
        &mut s,
        "batch",
        json!({ "commands": [ { "type": "add_track", "kind": "video" }, { "type": "add_track", "kind": "audio" } ] }),
    )
    .unwrap();
    call(&mut s, "undo", json!({})).unwrap();
    let history = call(&mut s, "get_history", json!({})).unwrap();
    assert_eq!(
        history,
        json!({
            "done": [ { "author": "codex", "commands": ["add_track"] } ],
            "undone": [ { "author": "codex", "commands": ["add_track", "add_track"] } ],
        })
    );
}
