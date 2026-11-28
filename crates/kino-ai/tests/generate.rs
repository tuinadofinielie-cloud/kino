//! Génération par API HTTP (étape 7.8), contre un petit serveur local : aucune vraie API, aucun appel payant.

use kino_ai::generate::{at_path, base64_decode};
use kino_ai::{Ai, AiConfig, Capability, HttpProvider, MemoryStore, SecretStore};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Une requête reçue : première ligne, en-têtes (minuscules), corps.
#[derive(Clone, Debug, Default)]
struct Seen {
    line: String,
    headers: BTreeMap<String, String>,
    body: String,
}

/// Un serveur qui rend, dans l'ordre, les réponses données (statut, type, corps) ; renvoie son adresse et ce
/// qu'il a reçu.
fn server(replies: Vec<(u16, &'static str, Vec<u8>)>) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for (status, kind, body) in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut s = Seen::default();
            reader.read_line(&mut s.line).unwrap();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                s.headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
            let len: usize = s.headers.get("content-length").map_or(0, |v| v.parse().unwrap());
            let mut got = vec![0; len];
            reader.read_exact(&mut got).unwrap();
            s.body = String::from_utf8_lossy(&got).into_owned();
            log.lock().unwrap().push(s);
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    (addr, seen)
}

fn provider(url: &str, extra: serde_json::Value, key: bool) -> HttpProvider {
    HttpProvider {
        name: "essai".into(),
        label: Some("API d'essai".into()),
        capabilities: vec!["generate_image".into(), "generate_voice".into()],
        url: url.into(),
        key_header: key.then(|| "Authorization".into()),
        key_prefix: "Bearer".into(),
        extra: serde_json::from_value(extra).unwrap(),
    }
}

fn ai(spec: HttpProvider, key: Option<&str>) -> Ai {
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let mut config = AiConfig::default();
    config.http.push(spec);
    let ai = Ai::new(config, secrets);
    if let Some(k) = key {
        ai.set_key("essai", k).unwrap();
    }
    ai
}

fn out_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kino-ai-gen-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn reponse_json_en_base64_avec_la_cle_et_la_demande() {
    let png = b"\x89PNG faux contenu".to_vec();
    let b64 = "iVBORyBmYXV4IGNvbnRlbnU=";
    assert_eq!(base64_decode(b64).unwrap(), png);
    let reply = json!({ "data": [{ "b64_json": b64 }] }).to_string().into_bytes();
    let (url, seen) = server(vec![(200, "application/json", reply)]);
    let spec = provider(
        &format!("{url}/v1/images"),
        json!({ "request": { "prompt": "{prompt}", "size": "512x512", "tags": ["{prompt}"] },
                "response": { "base64": "data.0.b64_json" }, "headers": { "X-Essai": "oui" } }),
        true,
    );
    let ai = ai(spec, Some("sk-essai"));
    let p = ai.generator(Capability::GenerateImage).unwrap();
    let dir = out_dir("b64");
    let file = p.generator().unwrap().generate(Capability::GenerateImage, "un chat \"roux\"", &dir).unwrap();
    assert_eq!(file, dir.join("image-1.png"));
    assert_eq!(std::fs::read(&file).unwrap(), png);
    let s = seen.lock().unwrap()[0].clone();
    assert!(s.line.starts_with("POST /v1/images"), "{}", s.line);
    assert_eq!(s.headers["authorization"], "Bearer sk-essai");
    assert_eq!(s.headers["x-essai"], "oui");
    let body: serde_json::Value = serde_json::from_str(&s.body).unwrap();
    assert_eq!(body, json!({ "prompt": "un chat \"roux\"", "size": "512x512", "tags": ["un chat \"roux\""] }));
}

#[test]
fn reponse_avec_une_adresse_a_telecharger_puis_fichier_brut_sans_cle() {
    // Le serveur répond d'abord une adresse vers lui-même, puis le fichier.
    let listener_reply =
        |base: &str| json!({ "audio": { "url": format!("{base}/fichier.mp3") } }).to_string().into_bytes();
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let base = format!("http://127.0.0.1:{port}");
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let replies = vec![(200u16, "application/json", listener_reply(&base)), (200, "audio/mpeg", b"ID3 son".to_vec())];
    std::thread::spawn(move || {
        for (status, kind, body) in replies {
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
            let mut b = vec![0; len];
            reader.read_exact(&mut b).unwrap();
            let head = format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    let spec = provider(&format!("{base}/voix"), json!({ "response": { "url": "audio.url" } }), false);
    let ai = ai(spec, None);
    let p = ai.generator(Capability::GenerateVoice).unwrap();
    let dir = out_dir("url");
    let file = p.generator().unwrap().generate(Capability::GenerateVoice, "Bonjour", &dir).unwrap();
    assert_eq!(file, dir.join("voix-1.mp3"));
    assert_eq!(std::fs::read(&file).unwrap(), b"ID3 son");

    // Sans `response` : la réponse est le fichier.
    let (url, _) = server(vec![(200, "image/png", b"brut".to_vec())]);
    let ai2 = self::ai(provider(&url, json!({ "extension": "webp" }), false), None);
    let file = ai2
        .generator(Capability::GenerateImage)
        .unwrap()
        .generator()
        .unwrap()
        .generate(Capability::GenerateImage, "x", &dir)
        .unwrap();
    assert_eq!(
        (file.file_name().unwrap().to_str().unwrap(), std::fs::read(&file).unwrap()),
        ("image-1.webp", b"brut".to_vec())
    );
}

#[test]
fn les_erreurs_de_l_api_sont_rapportees() {
    let (url, _) = server(vec![(401, "application/json", r#"{"error":"clé refusée"}"#.as_bytes().to_vec())]);
    let ai = ai(provider(&url, json!({}), true), Some("sk-mauvaise"));
    let e = ai
        .generator(Capability::GenerateImage)
        .unwrap()
        .generator()
        .unwrap()
        .generate(Capability::GenerateImage, "x", &out_dir("erreur"))
        .unwrap_err();
    assert!(e.contains("401") && e.contains("clé refusée"), "{e}");
    let (url, _) = server(vec![(200, "application/json", br#"{"data":[]}"#.to_vec())]);
    let ai = self::ai(provider(&url, json!({ "response": { "base64": "data.0.b64_json" } }), false), None);
    let e = ai
        .generator(Capability::GenerateImage)
        .unwrap()
        .generator()
        .unwrap()
        .generate(Capability::GenerateImage, "x", &out_dir("vide"))
        .unwrap_err();
    assert!(e.contains("data.0.b64_json"), "{e}");
}

#[test]
fn chemins_json_et_base64() {
    let v = json!({ "a": [{ "b": "c" }] });
    assert_eq!(at_path(&v, "a.0.b"), Some(&json!("c")));
    assert_eq!(at_path(&v, "a.1.b"), None);
    assert_eq!(base64_decode("aGVsbG8").unwrap(), b"hello");
    assert_eq!(base64_decode("aGVs\nbG8=").unwrap(), b"hello");
    assert!(base64_decode("a$b").is_err());
}
