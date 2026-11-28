//! Transcription par le protocole (étape 7.4), avec un faux transcripteur : le son est vraiment extrait par
//! FFmpeg, la transcription rangée dans le projet, lue en temps du média ou de la séquence, et changée en
//! sous-titres.

use kino_agent::kino_ai::fake::Fake;
use kino_agent::kino_ai::Ai;
use kino_agent::{skills, FileBackend, Server};
use kino_core::{Segment, Time, Transcript, Word};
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

fn s(x: f64) -> Time {
    Time::from_secs(x)
}

fn said() -> Transcript {
    Transcript {
        language: "fr".into(),
        provider: String::new(),
        segments: vec![
            Segment {
                start: s(1.0),
                end: s(2.0),
                text: "Bonjour à tous.".into(),
                words: vec![
                    Word { start: s(1.0), end: s(1.4), text: "Bonjour".into() },
                    Word { start: s(1.5), end: s(1.6), text: "à".into() },
                    Word { start: s(1.7), end: s(2.0), text: "tous.".into() },
                ],
            },
            Segment { start: s(3.0), end: s(3.8), text: "On commence.".into(), words: vec![] },
        ],
    }
}

fn setup(name: &str, ai: Ai) -> (Server<FileBackend>, u64, u64) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("voix.wav");
    let ok = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=f=220:d=5"])
        .arg(&wav)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok);
    let file = dir.join("projet.kino");
    let mut srv = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap()).with_ai(ai);
    let media =
        id(call(&mut srv, "import_media", json!({ "path": wav.display().to_string(), "kind": "audio" })).unwrap());
    let a = id(call(&mut srv, "add_track", json!({ "kind": "audio" })).unwrap());
    // Le clip montre le son de 0,5 s à 4,5 s, à partir de 10 s.
    let clip = id(call(
        &mut srv,
        "add_clip",
        json!({ "track_id": a, "media_id": media, "start": 10.0, "source_in": 0.5, "duration": 4.0 }),
    )
    .unwrap());
    (srv, media, clip)
}

#[test]
fn transcrire_lire_et_sous_titrer() {
    let fake = Arc::new(Fake::transcriber("faux", said()));
    let (mut srv, media, clip) = setup("transcription", Ai::default().with_provider(fake.clone()));

    let done = call(&mut srv, "transcribe_media", json!({ "media_id": media })).unwrap();
    assert_eq!((done["segments"].as_u64(), done["provider"].as_str()), (Some(2), Some("faux")));
    assert_eq!(done["text"], "Bonjour à tous.\nOn commence.");
    assert_eq!(fake.calls(), 1);

    // En temps du média, puis en temps de la séquence à travers le clip.
    let t = call(&mut srv, "get_transcript", json!({ "media_id": media })).unwrap();
    assert_eq!((t["time"].as_str(), t["segments"][0]["start"].as_f64()), (Some("media"), Some(1.0)));
    let t = call(&mut srv, "get_transcript", json!({ "clip_id": clip, "words": true })).unwrap();
    assert_eq!(t["time"], "sequence");
    assert_eq!(t["segments"][0]["start"], 10.5);
    assert_eq!(t["segments"][0]["words"][2]["text"], "tous.");
    assert_eq!(t["segments"][0]["words"][2]["start"], 11.2);

    // Sous-titres automatiques : une nouvelle piste de deux répliques, aux bons instants.
    let subs = call(&mut srv, "subtitles_from_transcript", json!({ "clip_id": clip })).unwrap();
    assert_eq!(subs["cues"], 2);
    let p = call(&mut srv, "get_project", json!({})).unwrap();
    let track = p["project"]["sequences"][0]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Sous-titres")
        .unwrap()
        .clone();
    let starts: Vec<f64> = track["clips"].as_array().unwrap().iter().map(|c| c["start"].as_f64().unwrap()).collect();
    assert_eq!(starts, [10.5, 12.5]);

    // Une transcription corrigée à la main, puis retirée.
    let mut fixed = said();
    fixed.segments[1].text = "On démarre.".into();
    call(&mut srv, "set_transcript", json!({ "media_id": media, "transcript": fixed })).unwrap();
    let t = call(&mut srv, "get_transcript", json!({ "media_id": media })).unwrap();
    assert_eq!(t["segments"][1]["text"], "On démarre.");
    call(&mut srv, "set_transcript", json!({ "media_id": media, "transcript": null })).unwrap();
    assert!(call(&mut srv, "get_transcript", json!({ "media_id": media })).unwrap_err().contains("transcribe_media"));
}

#[test]
fn sans_transcripteur_l_explication_est_rendue() {
    let (mut srv, media, _) = setup("transcription-absente", Ai::default());
    let e = call(&mut srv, "transcribe_media", json!({ "media_id": media })).unwrap_err();
    assert!(e.contains("Transcription") && e.contains("whisper"), "{e}");
}

#[test]
fn monter_par_le_texte() {
    let fake = Arc::new(Fake::transcriber("faux", said()));
    let (mut srv, media, clip) = setup("montage-texte", Ai::default().with_provider(fake));
    call(&mut srv, "transcribe_media", json!({ "media_id": media })).unwrap();

    // « à » (1,5–1,6 s du média, 11,0–11,1 s de la séquence) sans marge : une image de 1/30 s près.
    let done =
        call(&mut srv, "delete_transcript_words", json!({ "clip_id": clip, "text": "À", "padding": 0 })).unwrap();
    assert_eq!(done["removed"], "à");
    let p = call(&mut srv, "get_project", json!({})).unwrap();
    let clips = p["project"]["sequences"][0]["tracks"][0]["clips"].as_array().unwrap().clone();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[1]["start"], 11.0);
    call(&mut srv, "undo", json!({})).unwrap();

    // Par leur place : « Bonjour » et « tous. » (deux plages).
    let done = call(
        &mut srv,
        "delete_transcript_words",
        json!({ "clip_id": clip, "words": [{ "segment": 0, "word": 0 }, { "segment": 0, "word": 2 }] }),
    )
    .unwrap();
    assert_eq!(done["ranges"].as_array().unwrap().len(), 2);

    let e = call(&mut srv, "delete_transcript_words", json!({ "clip_id": clip, "text": "au revoir" })).unwrap_err();
    assert!(e.contains("n'est pas dans la transcription"), "{e}");
    let e = call(&mut srv, "delete_transcript_words", json!({ "clip_id": clip })).unwrap_err();
    assert!(e.contains("`text` ou `words`"), "{e}");
}
