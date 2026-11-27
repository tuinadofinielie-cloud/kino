//! `track_point` de bout en bout par le protocole : une vidéo où un objet
//! traverse l'image, un titre qui le suit, un seul Ctrl+Z.

use kino_agent::{skills, Backend, FileBackend, Server};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const W: usize = 160;
const H: usize = 120;

fn center(i: usize) -> (f64, f64) {
    (40.0 + 2.5 * i as f64, 60.0)
}

/// Une seconde de vidéo FFV1 à 30 i/s, 160×120 : un objet texturé va de gauche à droite.
fn video(dir: &Path) -> PathBuf {
    let out = dir.join("objet.mkv");
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}"), "-r", "30"])
        .args(["-i", "-", "-c:v", "ffv1", "-pix_fmt", "gray"])
        .arg(&out)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    let mut stdin = child.stdin.take().unwrap();
    for i in 0..30 {
        let (cx, cy) = center(i);
        let frame: Vec<u8> = (0..H)
            .flat_map(|y| {
                (0..W).map(move |x| {
                    let (dx, dy) = (x as f64 - cx, y as f64 - cy);
                    let inside = (1.0 - (dx * dx + dy * dy) / 300.0).max(0.0);
                    let v = 0.3 + inside * 0.3 * (0.5 * dx).sin() * (0.4 * dy + 1.0).cos();
                    (v * 255.0) as u8
                })
            })
            .collect();
        stdin.write_all(&frame).unwrap();
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    out
}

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

fn id(v: Value) -> Value {
    v["created_ids"][0].clone()
}

#[test]
fn a_title_follows_a_point_tracked_by_an_agent() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("suivi");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap());
    let main = s.backend().project().main().id;
    call(&mut s, "set_sequence", json!({ "sequence_id": main, "width": 160, "height": 120 })).unwrap();
    let media = id(call(&mut s, "import_media", json!({ "path": video(&dir), "kind": "video" })).unwrap());
    let v1 = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let v2 = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let clip = id(call(&mut s, "add_clip", json!({ "track_id": v1, "media_id": media, "start": 0.0 })).unwrap());
    let title =
        id(call(&mut s, "add_clip", json!({ "track_id": v2, "generator": "text", "start": 0.0, "duration": 1.0 }))
            .unwrap());

    // Mesurer seulement : rien ne change.
    let (x0, y0) = center(0);
    let measured = call(
        &mut s,
        "track_point",
        json!({ "clip_id": clip, "point": { "x": x0, "y": y0 }, "patch": 10, "search": 8 }),
    )
    .unwrap();
    assert_eq!(measured["frames"], 30);
    assert_eq!(measured["lost_at"], Value::Null);
    let last = measured["samples"].as_array().unwrap().last().unwrap().clone();
    assert!((last["x"].as_f64().unwrap() - center(29).0).abs() < 0.3, "{last}");
    let steps = s.backend().history().done.len();

    let applied = call(
        &mut s,
        "track_point",
        json!({ "clip_id": clip, "point": { "x": x0, "y": y0 }, "patch": 10, "search": 8, "apply": "clip", "target_clip_id": title }),
    )
    .unwrap();
    assert_eq!(applied["applied"], true);
    assert_eq!(s.backend().history().done.len(), steps + 1, "une seule étape");
    let project = s.backend().project();
    let keys = match project.clip(title.as_u64().unwrap()).unwrap().props.get("position") {
        Some(kino_core::Param::Animated(keys)) => keys.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(keys.len(), 30);
    let kino_core::Value::Point(p) = keys[29].value else { panic!() };
    assert!((p.x - (center(29).0 - x0)).abs() < 0.3 && p.y.abs() < 0.3, "{p:?}");

    // Une zone unie est refusée avec une explication.
    let e = call(&mut s, "track_point", json!({ "clip_id": clip, "point": { "x": 140, "y": 20 } })).unwrap_err();
    assert!(e.contains("sans détail") || e.contains("bord"), "{e}");
}
