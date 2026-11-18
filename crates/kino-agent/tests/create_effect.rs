//! `create_effect` : un agent écrit un effet (manifeste + WGSL), Kino le
//! vérifie, l'écrit dans le dossier de l'utilisateur et s'en sert aussitôt.
//! Un effet refusé ne laisse rien sur le disque et renvoie l'erreur du
//! compilateur ; un effet intégré n'est jamais remplacé.

use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-creer-effet").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn server(dir: &Path) -> Server<FileBackend> {
    let project = dir.join("projet.kino");
    let backend = FileBackend::open(&project, skills::dirs(Some(&project), None), &[]).unwrap();
    Server::new(backend.with_user_effects(dir.join("effets")))
}

fn call(server: &mut Server<FileBackend>, name: &str, args: Value) -> Result<Value, String> {
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": { "name": name, "arguments": args } });
    let reply = server.handle(&request).unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap().to_owned();
    if reply["result"]["isError"] == json!(true) {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

/// Un effet qui peint toute l'image de la couleur `tint`.
const PAINT: &str = "@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) { return; }
    textureStore(dst, vec2<i32>(id.xy), params.tint);
}
";

fn paint_manifest(default: [f64; 3]) -> Value {
    json!({
        "label": "Peinture",
        "description": "Peint toute l'image d'une couleur.",
        "params": [ { "name": "tint", "type": "color",
                      "default": { "r": default[0], "g": default[1], "b": default[2], "a": 1.0 } } ]
    })
}

/// Rend la séquence au milieu du clip et renvoie le pixel du centre.
fn center(s: &mut Server<FileBackend>, dir: &Path) -> [u8; 4] {
    let png = dir.join("image.png");
    call(s, "render_frame", json!({ "time": 1.0, "scale": 0.125, "path": png })).unwrap();
    let frame = kino_render::read_png(&png).unwrap();
    frame.pixel(frame.width / 2, frame.height / 2)
}

#[test]
fn a_created_effect_is_listed_used_and_rendered() {
    let dir = dir("cree");
    let mut s = server(&dir);
    let out = call(
        &mut s,
        "create_effect",
        json!({ "name": "peinture", "manifest": paint_manifest([1.0, 0.0, 0.0]), "shader": PAINT }),
    )
    .unwrap();
    assert_eq!(out["name"], "peinture");
    assert_eq!(out["kind"], "effect");
    assert_eq!(out["replaced"], false);
    assert_eq!(out["problems"], json!([]));
    assert_eq!(out["params"][0]["name"], "tint");
    let folder = dir.join("effets").join("peinture");
    assert_eq!(out["folder"], json!(folder.display().to_string()));
    assert_eq!(std::fs::read_to_string(folder.join("shader.wgsl")).unwrap(), PAINT);
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(folder.join("effect.json")).unwrap()).unwrap();
    assert_eq!(manifest["label"], "Peinture");

    let listed = call(&mut s, "list_effects", json!({})).unwrap();
    let mine = listed["effects"].as_array().unwrap().iter().find(|e| e["name"] == "peinture").expect("listé");
    assert_eq!(mine["builtin"], false);

    // Utilisable aussitôt : add_effect le connaît, et le rendu le montre.
    let track = call(&mut s, "add_track", json!({ "kind": "video" })).unwrap()["created_ids"][0].clone();
    let clip =
        call(&mut s, "add_clip", json!({ "track_id": track, "generator": "solid", "start": 0.0, "duration": 2.0 }))
            .unwrap()["created_ids"][0]
            .clone();
    call(&mut s, "add_effect", json!({ "clip_id": clip, "kind": "peinture" })).unwrap();
    assert_eq!(center(&mut s, &dir), [255, 0, 0, 255]);

    // Corrigé par l'agent sous le même nom : remplacé, et le rendu suit.
    let out = call(
        &mut s,
        "create_effect",
        json!({ "name": "peinture", "manifest": paint_manifest([0.0, 0.0, 1.0]), "shader": PAINT }),
    )
    .unwrap();
    assert_eq!(out["replaced"], true);
    assert_eq!(center(&mut s, &dir), [0, 0, 255, 255]);
    let leftovers: Vec<_> = std::fs::read_dir(dir.join("effets")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(leftovers, ["peinture"], "aucun dossier temporaire ne reste");

    // Un autre serveur (relancé plus tard) le charge depuis le disque.
    let mut again = server(&dir);
    assert!(call(&mut again, "list_effects", json!({})).unwrap()["effects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["name"] == "peinture"));
}

#[test]
fn a_refused_effect_writes_nothing_and_says_why() {
    let dir = dir("refuse");
    let mut s = server(&dir);
    let broken = "@compute @workgroup_size(8, 8)\nfn main(@builtin(global_invocation_id) id: vec3<u32>) {\n    let x = params.absent;\n}\n";
    let e = call(
        &mut s,
        "create_effect",
        json!({ "name": "casse", "manifest": paint_manifest([1.0, 0.0, 0.0]), "shader": broken }),
    )
    .unwrap_err();
    assert!(e.contains("shader.wgsl") && e.contains("absent"), "{e}");

    let e = call(
        &mut s,
        "create_effect",
        json!({ "name": "lent", "manifest": { "label": "Lent" },
        "shader": "@compute @workgroup_size(16, 16)\nfn main() {}\n" }),
    )
    .unwrap_err();
    assert!(e.contains("8 × 8"), "{e}");

    let e = call(&mut s, "create_effect", json!({ "name": "sans_nom", "manifest": { "label": "" }, "shader": PAINT }))
        .unwrap_err();
    assert!(e.contains("label"), "{e}");

    let e = call(
        &mut s,
        "create_effect",
        json!({ "name": "../dehors", "manifest": paint_manifest([1.0, 0.0, 0.0]), "shader": PAINT }),
    )
    .unwrap_err();
    assert!(e.contains("nom"), "{e}");

    // Un effet intégré garde sa place.
    let e = call(
        &mut s,
        "create_effect",
        json!({ "name": "exposure", "manifest": paint_manifest([1.0, 0.0, 0.0]), "shader": PAINT }),
    )
    .unwrap_err();
    assert!(e.contains("intégré"), "{e}");

    assert!(call(&mut s, "create_effect", json!({ "name": "x" })).unwrap_err().contains("manifest"));
    // Le manifeste peut aussi venir en texte.
    let text = paint_manifest([0.0, 1.0, 0.0]).to_string();
    call(&mut s, "create_effect", json!({ "name": "en_texte", "manifest": text, "shader": PAINT })).unwrap();

    let written: Vec<_> = std::fs::read_dir(dir.join("effets")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(written, ["en_texte"]);
    assert!(!dir.join("dehors").exists());
}

#[test]
fn without_a_user_folder_the_tool_says_so() {
    let dir = dir("sans-dossier");
    let project = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&project, skills::dirs(Some(&project), None), &[]).unwrap());
    let e = call(
        &mut s,
        "create_effect",
        json!({ "name": "peinture", "manifest": paint_manifest([1.0, 0.0, 0.0]), "shader": PAINT }),
    )
    .unwrap_err();
    assert!(e.contains("pas de dossier"), "{e}");
}
