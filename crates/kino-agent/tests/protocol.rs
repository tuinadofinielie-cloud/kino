//! Le protocole MCP de Kino, de bout en bout sur un projet en fichier :
//! initialisation, liste des outils, commandes, lots, annulation, skills,
//! effets, rendu, et les erreurs que l'agent doit pouvoir lire.

use kino_agent::{skills, Backend, FileBackend, Server};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn server(dir: &Path) -> Server<FileBackend> {
    let backend =
        FileBackend::open(&dir.join("projet.kino"), skills::dirs(Some(&dir.join("projet.kino")), None), &[]).unwrap();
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

/// Compte les écritures : sur une socket, chacune peut partir en paquet séparé.
#[derive(Default)]
struct Writes(Vec<Vec<u8>>);

impl std::io::Write for Writes {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.push(buf.to_vec());
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn each_reply_is_written_in_one_piece() {
    // Écrite morceau par morceau, une longue réponse mettait 19 ms à traverser le relais au lieu de 1.
    let dir = dir("une-ecriture");
    let mut s = server(&dir);
    let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n";
    let mut out = Writes::default();
    s.serve(input.as_bytes(), &mut out);
    assert_eq!(out.0.len(), 2, "une écriture par réponse");
    let first: Value = serde_json::from_slice(&out.0[0]).unwrap();
    assert!(first["result"]["tools"].as_array().unwrap().len() > 40);
    assert!(out.0.iter().all(|w| w.ends_with(b"\n") && w.iter().filter(|&&b| b == b'\n').count() == 1));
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
fn an_agent_puts_audio_effects_on_a_sound_clip() {
    let dir = dir("effets-audio");
    let mut s = server(&dir);
    let media = call(
        &mut s,
        "import_media",
        json!({ "path": dir.join("voix.wav"), "kind": "audio", "duration": 3.0, "has_audio": true }),
    )
    .unwrap()["created_ids"][0]
        .clone();
    let track = call(&mut s, "add_track", json!({ "kind": "audio" })).unwrap()["created_ids"][0].clone();
    let clip = call(&mut s, "add_clip", json!({ "track_id": track, "media_id": media, "start": 0.0, "duration": 3.0 }))
        .unwrap()["created_ids"][0]
        .clone();
    let effect = call(
        &mut s,
        "add_effect",
        json!({ "clip_id": clip, "kind": "equalizer", "params": { "low_gain": -6, "high_gain": 3 } }),
    )
    .unwrap()["created_ids"][0]
        .clone();
    call(&mut s, "add_effect", json!({ "clip_id": clip, "kind": "fade", "params": { "fade_in": 0.5 } })).unwrap();
    let kinds: Vec<String> =
        s.backend().project().main().tracks[0].clips[0].effects.iter().map(|e| e.kind.clone()).collect();
    assert_eq!(kinds, ["equalizer", "fade"]);
    let err = call(&mut s, "set_param", json!({ "effect_id": effect, "name": "low_gain", "value": 40 })).unwrap_err();
    assert!(err.contains("entre -24 et 24"), "{err}");
    let err = call(&mut s, "add_effect", json!({ "clip_id": clip, "kind": "vignette" })).unwrap_err();
    assert!(err.contains("piste vidéo"), "{err}");
    let listed = call(&mut s, "list_effects", json!({})).unwrap();
    let audio: Vec<&str> = listed["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "audio")
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(audio, ["compressor", "denoise", "equalizer", "fade", "gain"]);
}

#[test]
fn subtitles_go_in_from_a_file_and_back_out() {
    let dir = dir("sous-titres");
    let mut s = server(&dir);
    let srt = dir.join("film.srt");
    std::fs::write(
        &srt,
        "1\n00:00:01,000 --> 00:00:02,500\nBonjour.\n\n2\n00:00:03,000 --> 00:00:04,000\n<i>Au revoir</i>\n",
    )
    .unwrap();
    let imported =
        call(&mut s, "import_srt", json!({ "path": srt, "offset": 0.5, "style": { "font_size": 40 } })).unwrap();
    assert_eq!(imported["cues"], 2);
    let track = imported["track_id"].clone();
    let clips = imported["clip_ids"].as_array().unwrap().clone();
    let project = s.backend().project();
    let first = project.clip(clips[0].as_u64().unwrap()).unwrap();
    assert_eq!((first.start.as_secs(), first.end().as_secs()), (1.5, 3.0));
    assert_eq!(first.prop("font_size", kino_core::Time::ZERO), Some(kino_core::Value::Number(40.0)));
    // Exporté puis relu : les mêmes répliques, décalées.
    let out = dir.join("sortie.srt");
    let exported = call(&mut s, "export_srt", json!({ "track_id": track, "path": out })).unwrap();
    assert_eq!(exported["cues"], 2);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("00:00:01,500 --> 00:00:03,000\r\nBonjour.") && text.contains("Au revoir"), "{text}");
    // Posés directement par un agent (une transcription, par exemple), sur une nouvelle piste.
    let added =
        call(&mut s, "add_subtitles", json!({ "cues": [{ "start": 5.0, "end": 6.0, "text": "Fin" }] })).unwrap();
    assert_eq!(added["created_ids"].as_array().unwrap().len(), 2);
    let e = call(&mut s, "import_srt", json!({ "path": dir.join("absent.srt") })).unwrap_err();
    assert!(e.contains("absent.srt"), "{e}");
}

#[test]
fn skills_are_listed_and_read_but_never_outside_their_folder() {
    let dir = dir("skills");
    std::fs::create_dir_all(dir.join("skills")).unwrap();
    std::fs::write(dir.join("skills").join("montage-rapide.md"), "# Monter vite\n\nCouper sur le temps.").unwrap();
    std::fs::write(dir.join("secret.md"), "à ne pas lire").unwrap();
    let mut s = server(&dir);
    let listed = call(&mut s, "list_skills", json!({})).unwrap();
    assert_eq!(listed["skills"], json!([{ "name": "montage-rapide", "summary": "Monter vite", "origin": "project" }]));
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

/// Deux plans de couleur unie : rouge de 0 à 2 s, bleu de 3 à 4 s (un trou entre).
fn two_shots(s: &mut Server<FileBackend>) -> (Value, Value) {
    let track = call(s, "add_track", json!({ "kind": "video" })).unwrap()["created_ids"][0].clone();
    let mut shot = |start: f64, duration: f64, (r, g, b): (f64, f64, f64)| {
        let clip = call(
            s,
            "add_clip",
            json!({ "track_id": track, "generator": "solid", "start": start, "duration": duration }),
        )
        .unwrap()["created_ids"][0]
            .clone();
        let color = json!({ "r": r, "g": g, "b": b, "a": 1.0 });
        call(s, "set_clip_prop", json!({ "clip_id": clip, "name": "color", "value": color })).unwrap();
        clip
    };
    let red = shot(0.0, 2.0, (1.0, 0.0, 0.0));
    let blue = shot(3.0, 1.0, (0.0, 0.0, 1.0));
    (red, blue)
}

#[test]
fn the_timeline_summary_lists_tracks_clips_and_gaps() {
    let dir = dir("resume");
    let mut s = server(&dir);
    let (red, blue) = two_shots(&mut s);
    call(&mut s, "add_track", json!({ "kind": "audio" })).unwrap();
    call(&mut s, "add_marker", json!({ "time": 1.5, "name": "chute" })).unwrap();
    let summary = call(&mut s, "timeline_summary", json!({})).unwrap()["summary"].as_str().unwrap().to_owned();
    let lines: Vec<&str> = summary.lines().collect();
    assert!(lines[0].contains("durée 4.00s") && lines[0].contains("2 piste(s)"), "{summary}");
    assert!(lines[1].starts_with("V1 ") && lines[1].contains("2 clip(s)"), "{summary}");
    assert_eq!(lines[2], format!("  clip {red} : 0.00s → 2.00s (2.00s), couleur unie depuis 0.00s"));
    assert_eq!(lines[3], "  trou 2.00s → 3.00s (1.00s)");
    assert!(lines[4].starts_with(&format!("  clip {blue} : 3.00s → 4.00s")), "{summary}");
    assert!(lines[5].starts_with("A1 ") && lines[5].contains("0 clip(s)"), "{summary}");
    assert_eq!(lines[6], "Repères : 1.50s chute");
    assert!(call(&mut s, "timeline_summary", json!({ "sequence_id": 999 })).unwrap_err().contains("introuvable"));
}

#[test]
fn a_contact_sheet_puts_frames_of_a_range_side_by_side() {
    let dir = dir("planche");
    let mut s = server(&dir);
    two_shots(&mut s);
    let png = dir.join("planche.png");
    let out =
        call(&mut s, "contact_sheet", json!({ "count": 4, "columns": 2, "tile_width": 64, "path": png })).unwrap();
    // 4 images d'une seconde chacune, au milieu de chaque seconde.
    assert_eq!(out["times"], json!([0.5, 1.5, 2.5, 3.5]));
    // 1920×1080 réduit à 64 de large : 36 de haut ; 2×2 avec des filets de 4 pixels.
    assert_eq!((out["width"].as_u64(), out["height"].as_u64()), (Some(2 * 64 + 3 * 4), Some(2 * 36 + 3 * 4)));
    let sheet = kino_render::read_png(&png).unwrap();
    let center = |col: u32, row: u32| sheet.pixel(4 + col * 68 + 32, 4 + row * 40 + 18);
    assert_eq!(center(0, 0)[..3], [255, 0, 0], "rouge à 0,5 s");
    assert_eq!(center(1, 0)[..3], [255, 0, 0], "rouge à 1,5 s");
    assert_eq!(center(0, 1)[..3], [0, 0, 0], "le trou est noir");
    assert_eq!(center(1, 1)[..3], [0, 0, 255], "bleu à 3,5 s");
    assert_eq!(sheet.pixel(1, 1)[..3], [24, 24, 24], "filet sombre");

    let err = call(&mut s, "contact_sheet", json!({ "start": 3.0, "end": 1.0 })).unwrap_err();
    assert!(err.contains("après"), "{err}");
    assert!(call(&mut s, "contact_sheet", json!({ "count": 0 })).unwrap_err().contains("de 1 à 48"));
    let empty = self::dir("planche-vide");
    assert!(call(&mut server(&empty), "contact_sheet", json!({})).unwrap_err().contains("vide"));
}

#[test]
fn interface_tools_say_they_need_the_application() {
    let dir = dir("sans-interface");
    let mut s = server(&dir);
    for (tool, args) in [
        ("get_playhead", json!({})),
        ("set_playhead", json!({ "time": 1.0 })),
        ("get_selection", json!({})),
        ("select_clips", json!({ "clip_ids": [] })),
    ] {
        let err = call(&mut s, tool, args).unwrap_err();
        assert!(err.starts_with("seulement dans l'application"), "{tool} : {err}");
    }
}
