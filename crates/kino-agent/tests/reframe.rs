//! Recadrage vertical par le protocole (étape 7.6).

use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command as Process;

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

fn id(v: Value) -> u64 {
    v["created_ids"][0].as_u64().unwrap()
}

#[test]
fn une_sequence_verticale_qui_suit_le_sujet() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("recadrage");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("mire.mkv");
    let ok = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2"])
        .args(["-f", "lavfi", "-i", "sine=d=2", "-c:v", "ffv1", "-c:a", "pcm_s16le"])
        .arg(&video)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok);
    let file = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap());
    let main = call(&mut s, "get_project", json!({})).unwrap()["project"]["sequences"][0]["id"].as_u64().unwrap();
    call(
        &mut s,
        "set_sequence",
        json!({ "sequence_id": main, "width": 320, "height": 180, "fps": { "num": 25, "den": 1 } }),
    )
    .unwrap();
    let media =
        id(call(&mut s, "import_media", json!({ "path": video.display().to_string(), "kind": "video" })).unwrap());
    let v = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let a = id(call(&mut s, "add_track", json!({ "kind": "audio" })).unwrap());
    call(&mut s, "add_clip", json!({ "track_id": v, "media_id": media, "start": 0.0, "audio_track_id": a })).unwrap();

    let made = call(&mut s, "reframe_sequence", json!({ "aspect": "4:5" })).unwrap();
    assert_eq!((made["width"].as_u64(), made["height"].as_u64()), (Some(144), Some(180)), "{made}");
    let new_seq = made["sequence_id"].as_u64().unwrap();
    let p = call(&mut s, "get_project", json!({})).unwrap();
    let seq = p["project"]["sequences"].as_array().unwrap().iter().find(|q| q["id"] == new_seq).unwrap().clone();
    assert_eq!(seq["name"], "Séquence 1 4:5", "{}", seq["name"]);
    let tracks = seq["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 2, "vidéo et son");
    assert_eq!(tracks[0]["clips"][0]["source"]["sequence"], main);

    // La séquence recadrée se rend.
    let png = dir.join("vertical.png");
    call(&mut s, "render_frame", json!({ "sequence_id": new_seq, "time": 1.0, "path": png.display().to_string() }))
        .unwrap();
    assert!(png.is_file());

    assert!(call(&mut s, "reframe_sequence", json!({ "aspect": "vertical" })).unwrap_err().contains("aspect"));
    call(&mut s, "undo", json!({})).unwrap();
    let p = call(&mut s, "get_project", json!({})).unwrap();
    assert_eq!(p["project"]["sequences"].as_array().unwrap().len(), 1);
}
