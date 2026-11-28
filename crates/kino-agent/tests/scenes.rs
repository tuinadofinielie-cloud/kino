//! Changements de plan par le protocole (étape 7.3) : repérés, puis coupés ou marqués en un seul Ctrl+Z.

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
fn les_plans_d_une_video_sont_coupes_ou_marques() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("plans");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("plans.mkv");
    // Une mire 0–2 s, des barres 2–3 s, du bleu 3–4 s, avec un son continu.
    let status = Process::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2"])
        .args(["-f", "lavfi", "-i", "smptebars=s=160x90:r=25:d=1"])
        .args(["-f", "lavfi", "-i", "color=c=0x3060a0:s=160x90:r=25:d=1"])
        .args(["-f", "lavfi", "-i", "sine=f=440:d=4"])
        .args(["-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]", "-map", "[v]", "-map", "3:a"])
        .args(["-c:v", "ffv1", "-c:a", "pcm_s16le"])
        .arg(&video)
        .status()
        .expect("ffmpeg");
    assert!(status.success());
    let file = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap());
    let main = call(&mut s, "get_project", json!({})).unwrap()["project"]["sequences"][0]["id"].as_u64().unwrap();
    call(&mut s, "set_sequence", json!({ "sequence_id": main, "fps": { "num": 25, "den": 1 } })).unwrap();
    let media =
        id(call(&mut s, "import_media", json!({ "path": video.display().to_string(), "kind": "video" })).unwrap());
    let v = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let a = id(call(&mut s, "add_track", json!({ "kind": "audio" })).unwrap());
    call(&mut s, "add_clip", json!({ "track_id": v, "media_id": media, "start": 0.0, "audio_track_id": a })).unwrap();

    let found = call(&mut s, "detect_scene_cuts", json!({})).unwrap();
    let times: Vec<f64> = found["cuts"].as_array().unwrap().iter().map(|c| c["time"].as_f64().unwrap()).collect();
    assert_eq!(times, [2.0, 3.0], "{found}");

    call(&mut s, "split_at_scene_cuts", json!({})).unwrap();
    let project = call(&mut s, "get_project", json!({})).unwrap();
    let tracks = &project["project"]["sequences"][0]["tracks"];
    assert_eq!(tracks[0]["clips"].as_array().unwrap().len(), 3, "trois plans");
    assert_eq!(tracks[1]["clips"].as_array().unwrap().len(), 3, "le son lié est coupé avec l'image");
    call(&mut s, "undo", json!({})).unwrap();

    call(&mut s, "split_at_scene_cuts", json!({ "as_markers": true })).unwrap();
    let project = call(&mut s, "get_project", json!({})).unwrap();
    let seq = &project["project"]["sequences"][0];
    assert_eq!(seq["tracks"][0]["clips"].as_array().unwrap().len(), 1);
    let markers: Vec<f64> = seq["markers"].as_array().unwrap().iter().map(|m| m["time"].as_f64().unwrap()).collect();
    assert_eq!(markers, [2.0, 3.0]);

    // Un seuil très haut ne trouve rien ; un seuil impossible est refusé.
    let none = call(&mut s, "detect_scene_cuts", json!({ "threshold": 1.0 })).unwrap();
    assert_eq!(none["count"], 0);
    assert!(call(&mut s, "detect_scene_cuts", json!({ "threshold": 3 })).unwrap_err().contains("threshold"));
}
