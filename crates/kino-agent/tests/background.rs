//! Suppression de l'arrière-plan (étape 7.7), avec un faux détoureur : la moitié gauche est le « sujet ». Le
//! rendu doit montrer la mire à gauche et le fond bleu de la piste du dessous à droite.

use kino_agent::kino_ai::fake::Fake;
use kino_agent::kino_ai::Ai;
use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command as Process;
use std::sync::Arc;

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

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Process::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().expect("ffmpeg").success();
    assert!(ok, "{args:?}");
}

#[test]
fn le_sujet_reste_et_le_fond_de_dessous_apparait() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("detourage");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("mire.mkv");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=0.4", "-c:v", "ffv1"], &video);
    let mask = dir.join("masque.png");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=black:s=320x180,drawbox=x=0:y=0:w=160:h=180:color=white:t=fill",
            "-frames:v",
            "1",
        ],
        &mask,
    );
    let fake = Arc::new(Fake::segmenter("faux détoureur", mask));
    let file = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap())
        .with_ai(Ai::default().with_provider(fake.clone()));
    let main = call(&mut s, "get_project", json!({})).unwrap()["project"]["sequences"][0]["id"].as_u64().unwrap();
    call(
        &mut s,
        "set_sequence",
        json!({ "sequence_id": main, "width": 320, "height": 180, "fps": { "num": 25, "den": 1 } }),
    )
    .unwrap();
    let back = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let blue =
        id(call(&mut s, "add_clip", json!({ "track_id": back, "generator": "solid", "start": 0.0, "duration": 0.4 }))
            .unwrap());
    call(
        &mut s,
        "set_clip_prop",
        json!({ "clip_id": blue, "name": "color", "value": { "r": 0.0, "g": 0.0, "b": 1.0, "a": 1.0 } }),
    )
    .unwrap();
    let front = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let titles = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let media =
        id(call(&mut s, "import_media", json!({ "path": video.display().to_string(), "kind": "video" })).unwrap());
    let clip = id(call(&mut s, "add_clip", json!({ "track_id": front, "media_id": media, "start": 0.0 })).unwrap());

    call(&mut s, "remove_background", json!({ "clip_id": clip })).unwrap();
    assert_eq!(fake.calls(), 10, "une image par image de la séquence (0,4 s à 25 i/s)");
    let p = call(&mut s, "get_project", json!({})).unwrap();
    let tracks = p["project"]["sequences"][0]["tracks"].as_array().unwrap().clone();
    let ids: Vec<u64> = tracks.iter().map(|t| t["id"].as_u64().unwrap()).collect();
    assert_eq!(ids.len(), 4);
    assert_eq!((ids[0], ids[1], ids[3]), (back, front, titles), "la piste du cache juste au-dessus du clip");
    assert_eq!(tracks[2]["name"], "Détourage");
    assert_eq!(tracks[1]["clips"][0]["props"]["matte"], "luma");
    let matte_path = p["project"]["media"].as_array().unwrap().last().unwrap()["path"].as_str().unwrap().to_owned();
    assert!(
        Path::new(&matte_path).is_file() && matte_path.ends_with(&format!("mire.detourage-{clip}.mkv")),
        "{matte_path}"
    );

    let png = dir.join("rendu.png");
    call(&mut s, "render_frame", json!({ "time": 0.2, "path": png.display().to_string() })).unwrap();
    let image = kino_render::read_png(&png).unwrap();
    let [r, g, b, _] = image.pixel(260, 90);
    assert!(b > 200 && r < 40 && g < 40, "à droite, le fond bleu : {r} {g} {b}");
    let [r, g, b, _] = image.pixel(60, 140);
    assert!(!(b > 200 && r < 40 && g < 40), "à gauche, la mire : {r} {g} {b}");

    // Un seul Ctrl+Z remet tout comme avant (le fichier de cache reste sur le disque).
    call(&mut s, "undo", json!({})).unwrap();
    let p = call(&mut s, "get_project", json!({})).unwrap();
    assert_eq!(p["project"]["sequences"][0]["tracks"].as_array().unwrap().len(), 3);

    // Sans détoureur : l'explication.
    let mut bare = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap());
    let e = call(&mut bare, "remove_background", json!({ "clip_id": clip })).unwrap_err();
    assert!(e.contains("Détourage"), "{e}");
}
