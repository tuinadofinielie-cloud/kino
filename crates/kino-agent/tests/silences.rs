//! Silences par le protocole (étape 7.2) : repérés sur le vrai mixage d'un fichier son, puis retirés en un seul
//! Ctrl+Z.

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

/// Un WAV mono 16 bits à 48 kHz : des morceaux (secondes, amplitude) d'un la à 440 Hz.
fn write_wav(path: &Path, parts: &[(f64, f64)]) {
    let rate = 48_000u32;
    let mut data = Vec::new();
    let mut n = 0u64;
    for &(secs, amp) in parts {
        for _ in 0..(secs * rate as f64).round() as u64 {
            let x = amp * (2.0 * std::f64::consts::PI * 440.0 * n as f64 / rate as f64).sin();
            data.extend_from_slice(&((x * 32767.0) as i16).to_le_bytes());
            n += 1;
        }
    }
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).unwrap();
}

fn round(x: &Value) -> f64 {
    (x.as_f64().unwrap() * 100.0).round() / 100.0
}

#[test]
fn les_silences_d_une_voix_sont_reperes_puis_retires_en_un_seul_ctrl_z() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("silences");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("voix.wav");
    // Parole 0–2 s, silence 2–4 s, parole 4–5 s, respiration 5–5,3 s (gardée), parole 5,3–6 s.
    write_wav(&wav, &[(2.0, 0.5), (2.0, 0.0), (1.0, 0.5), (0.3, 0.0), (0.7, 0.5)]);
    let file = dir.join("projet.kino");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap());

    let media = call(&mut s, "import_media", json!({ "path": wav.display().to_string(), "kind": "audio" })).unwrap()
        ["created_ids"][0]
        .as_u64()
        .unwrap();
    let a = call(&mut s, "add_track", json!({ "kind": "audio" })).unwrap()["created_ids"][0].as_u64().unwrap();
    call(&mut s, "add_clip", json!({ "track_id": a, "media_id": media, "start": 0.0 })).unwrap();

    let found = call(&mut s, "detect_silences", json!({})).unwrap();
    assert_eq!(found["count"], 1, "{found}");
    let r = &found["silences"][0];
    assert_eq!((round(&r["start"]), round(&r["end"])), (2.1, 3.9), "{found}");
    assert_eq!(round(&found["duration_before"]), 6.0);
    let history = call(&mut s, "get_history", json!({})).unwrap();

    let done = call(&mut s, "remove_silences", json!({})).unwrap();
    assert_eq!(round(&done["duration_after"]), 4.2, "{done}");
    let project = call(&mut s, "get_project", json!({})).unwrap();
    let clips = project["project"]["sequences"][0]["tracks"][0]["clips"].as_array().unwrap().clone();
    assert_eq!(clips.len(), 2);
    assert_eq!((round(&clips[1]["start"]), round(&clips[1]["source_in"])), (2.1, 3.9));

    call(&mut s, "undo", json!({})).unwrap();
    let after_undo = call(&mut s, "get_history", json!({})).unwrap();
    assert_eq!(after_undo["done"], history["done"], "un seul Ctrl+Z");
    assert_eq!(after_undo["undone"][0]["commands"], json!(["remove_ranges"]));

    // Des réglages impossibles sont refusés avec la raison.
    let e = call(&mut s, "detect_silences", json!({ "min_duration": 0.2, "padding": 0.15 })).unwrap_err();
    assert!(e.contains("padding"), "{e}");
    let e = call(&mut s, "detect_silences", json!({ "threshold_db": 6 })).unwrap_err();
    assert!(e.contains("threshold_db"), "{e}");
    // Le même retrait fait à la main avec remove_ranges.
    call(&mut s, "remove_ranges", json!({ "ranges": [{ "start": 2.1, "end": 3.9 }] })).unwrap();
    let after = call(&mut s, "get_project", json!({})).unwrap();
    assert_eq!(round(&after["durations"][0]["duration"]), 4.2);
}
