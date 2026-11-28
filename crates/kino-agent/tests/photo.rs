//! Documents photo par le protocole (étape 8.1) : un agent crée une image, y pose un titre, la rend.

use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::path::Path;

fn call(server: &mut Server<FileBackend>, name: &str, args: Value) -> Result<Value, String> {
    let reply = server
        .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } }))
        .unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap().to_owned();
    if reply["result"]["isError"] == json!(true) {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

#[test]
fn un_agent_fait_une_image_avec_un_titre() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("photo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("affiche.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap());
    let made = call(
        &mut s,
        "add_photo_document",
        json!({ "width": 400, "height": 300, "background": { "r": 0.0, "g": 0.0, "b": 0.5, "a": 1.0 }, "main": true }),
    )
    .unwrap();
    let seq = made["created_ids"][0].as_u64().unwrap();
    let layer = call(&mut s, "add_track", json!({ "sequence_id": seq, "kind": "video", "name": "Titre" })).unwrap()
        ["created_ids"][0]
        .as_u64()
        .unwrap();
    // Le début et la durée donnés sont ignorés : un calque d'image commence à 0 et dure une image.
    let clip =
        call(&mut s, "add_clip", json!({ "track_id": layer, "generator": "text", "start": 3.0, "duration": 2.0 }))
            .unwrap()["created_ids"][0]
            .as_u64()
            .unwrap();
    call(&mut s, "set_clip_prop", json!({ "clip_id": clip, "name": "text", "value": "SOLDES" })).unwrap();
    let p = call(&mut s, "get_project", json!({})).unwrap();
    let main = &p["project"]["sequences"][0];
    assert_eq!((main["id"].as_u64(), main["still"].as_bool()), (Some(seq), Some(true)));
    assert_eq!(main["tracks"][1]["clips"][0]["start"], 0.0);

    let png = dir.join("affiche.png");
    call(&mut s, "render_frame", json!({ "time": 0.0, "path": png.display().to_string() })).unwrap();
    let image = kino_render::read_png(&png).unwrap();
    assert_eq!((image.width, image.height), (400, 300));
    let [r, g, b, _] = image.pixel(5, 5);
    assert!(r < 10 && g < 10 && (100..=150).contains(&b), "fond bleu nuit : {r} {g} {b}");
}
