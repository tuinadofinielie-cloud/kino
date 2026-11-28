//! L'état des fournisseurs d'IA par le protocole (étape 7.1).

use kino_agent::kino_ai::fake::Fake;
use kino_agent::kino_ai::{Ai, AiConfig, Capability, HttpProvider, MemoryStore};
use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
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

fn server(name: &str, ai: Ai) -> Server<FileBackend> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("projet.kino");
    Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap()).with_ai(ai)
}

fn capability<'a>(state: &'a Value, name: &str) -> &'a Value {
    state["capabilities"].as_array().unwrap().iter().find(|c| c["capability"] == name).unwrap()
}

#[test]
fn list_ai_providers_dit_ce_qui_est_pret_et_pourquoi_le_reste_ne_l_est_pas() {
    let mut config = AiConfig::default();
    config.http.push(HttpProvider {
        name: "images".into(),
        label: Some("Images (API)".into()),
        capabilities: vec!["generate_image".into()],
        url: "https://api.example.com/v1/images".into(),
        key_header: Some("Authorization".into()),
        key_prefix: "Bearer".into(),
        extra: BTreeMap::new(),
    });
    let ai = Ai::new(config, Arc::new(MemoryStore::default()))
        .with_provider(Arc::new(Fake::ready("faux", &[Capability::Transcribe])));
    let mut s = server("ia-etat", ai.clone());

    let state = call(&mut s, "list_ai_providers", json!({})).unwrap();
    assert_eq!(capability(&state, "transcribe")["provider"], "faux");
    let image = capability(&state, "generate_image");
    assert_eq!(image["ready"], false);
    assert!(image["explanation"].as_str().unwrap().contains("Images (API) : pas de clé"), "{image}");
    let kinds: Vec<_> = state["providers"].as_array().unwrap().iter().map(|p| p["kind"].clone()).collect();
    assert_eq!(kinds, [json!("fake"), json!("local"), json!("http")]);

    // La clé saisie par l'utilisateur rend la fonction prête, sans jamais apparaître dans la réponse.
    ai.set_key("images", "sk-cle-de-test").unwrap();
    let state = call(&mut s, "list_ai_providers", json!({})).unwrap();
    assert_eq!(capability(&state, "generate_image")["provider"], "images");
    assert!(!state.to_string().contains("sk-cle-de-test"));
}

#[test]
fn aucun_outil_ne_touche_aux_cles() {
    let tools = kino_agent::tools::list();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"list_ai_providers"));
    let about_keys = |n: &&str| n.split('_').any(|w| ["key", "keys", "secret", "secrets", "token"].contains(&w));
    assert!(!names.iter().any(about_keys), "{names:?}");
}
