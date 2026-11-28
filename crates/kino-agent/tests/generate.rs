//! Génération par API (étape 7.8) : un petit serveur local rend une vraie image, importée comme un média
//! ordinaire, rangée à côté du projet.

use kino_agent::kino_ai::{Ai, AiConfig, HttpProvider, MemoryStore};
use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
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

/// Répond une fois `body` à la première requête reçue.
fn serve_once(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/images", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).unwrap();
            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap();
            }
            if h.trim_end().is_empty() {
                break;
            }
        }
        let mut got = vec![0; len];
        reader.read_exact(&mut got).unwrap();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
    });
    url
}

#[test]
fn une_image_generee_devient_un_media() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("generation");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("source.png");
    let ok = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=red:s=64x48", "-frames:v", "1"])
        .arg(&png)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok);
    let url = serve_once(std::fs::read(&png).unwrap());
    let mut config = AiConfig::default();
    config.http.push(HttpProvider {
        name: "local".into(),
        label: Some("Serveur local".into()),
        capabilities: vec!["generate_image".into()],
        url,
        key_header: None,
        key_prefix: String::new(),
        extra: Default::default(),
    });
    let ai = Ai::new(config, Arc::new(MemoryStore::default()));
    let file = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap()).with_ai(ai);

    let made = call(&mut s, "generate_media", json!({ "kind": "image", "prompt": "un carré rouge" })).unwrap();
    assert_eq!(made["provider"], "Serveur local");
    assert_eq!(Path::new(made["path"].as_str().unwrap()), dir.join("genere").join("image-1.png"));
    let p = call(&mut s, "get_project", json!({})).unwrap();
    let media = &p["project"]["media"][0];
    assert_eq!(
        (media["kind"].as_str(), media["width"].as_u64(), media["height"].as_u64()),
        (Some("image"), Some(64), Some(48))
    );

    // Sans générateur pour la voix : l'explication ; une sorte inconnue : refusée.
    let e = call(&mut s, "generate_media", json!({ "kind": "voice", "prompt": "Bonjour" })).unwrap_err();
    assert!(e.contains("Génération de voix"), "{e}");
    assert!(call(&mut s, "generate_media", json!({ "kind": "hologramme", "prompt": "x" }))
        .unwrap_err()
        .contains("`kind`"));
}
