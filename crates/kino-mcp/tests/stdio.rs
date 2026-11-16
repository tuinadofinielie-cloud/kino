//! Le binaire `kino-mcp` en entrée/sortie standard, comme le lance un agent.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn an_agent_talks_to_kino_mcp_over_stdio() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-mcp-stdio");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("film.kino");
    let mut child = Command::new(env!("CARGO_BIN_EXE_kino-mcp"))
        .args(["--project".as_ref(), project.as_os_str(), "--skills".as_ref(), dir.join("skills").as_os_str()])
        // Aucune application : même si Kino est ouvert sur la machine, le test reste sur son fichier.
        .args(["--agent-file".as_ref(), dir.join("absent.json").as_os_str()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |msg: Value| -> Option<Value> {
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        msg.get("id")?;
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        Some(serde_json::from_str(&line).unwrap())
    };
    let init = ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "essai" } } }))
    .unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "kino");
    assert!(ask(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    let added = ask(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "add_track", "arguments": { "kind": "video" } } }))
    .unwrap();
    assert_eq!(added["result"]["isError"], Value::Null, "{added}");
    drop(stdin);
    assert!(child.wait().unwrap().success(), "fin propre quand l'entrée se ferme");
    let saved = std::fs::read_to_string(&project).unwrap();
    assert!(saved.contains("\"tracks\""), "projet enregistré");
    assert_eq!(serde_json::from_str::<Value>(&saved).unwrap()["sequences"][0]["tracks"].as_array().unwrap().len(), 1);
}
