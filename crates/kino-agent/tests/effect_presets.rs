//! Préréglages d'effets par le protocole : enregistrer la pile d'un clip,
//! la poser sur un autre (un seul Ctrl+Z), refuser ce qui ne va pas.

use kino_agent::{skills, Backend, FileBackend, Server};
use kino_core::{Param, Value as KValue};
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

fn id(v: Value) -> u64 {
    v["created_ids"][0].as_u64().unwrap()
}

#[test]
fn a_stack_of_effects_is_saved_and_applied_elsewhere() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-agent").join("preglages-effets");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("projet.kino");
    let presets = dir.join("effect_presets");
    let mut s = Server::new(FileBackend::open(&file, skills::dirs(Some(&file), None), &[]).unwrap())
        .with_effect_presets_dir(presets.clone());

    let v = id(call(&mut s, "add_track", json!({ "kind": "video" })).unwrap());
    let a = id(call(&mut s, "add_clip", json!({ "track_id": v, "generator": "solid", "start": 0.0, "duration": 2.0 }))
        .unwrap());
    let b = id(call(&mut s, "add_clip", json!({ "track_id": v, "generator": "solid", "start": 3.0, "duration": 1.0 }))
        .unwrap());
    call(&mut s, "add_effect", json!({ "clip_id": a, "kind": "gaussian_blur", "params": { "radius": 6 } })).unwrap();
    let vignette = id(call(&mut s, "add_effect", json!({ "clip_id": a, "kind": "vignette" })).unwrap());
    for (t, v) in [(0.0, 0.2), (1.5, 0.9)] {
        call(&mut s, "set_keyframe", json!({ "effect_id": vignette, "param": "amount", "time": t, "value": v }))
            .unwrap();
    }
    call(&mut s, "add_effect", json!({ "clip_id": b, "kind": "invert" })).unwrap();

    let saved =
        call(&mut s, "save_effect_preset", json!({ "clip_id": a, "name": "look_doux", "label": "Look doux" })).unwrap();
    assert_eq!(saved["effects"], 2);
    assert!(presets.join("look_doux.json").exists());
    let listed = call(&mut s, "list_effect_presets", json!({})).unwrap();
    assert_eq!(listed["presets"][0]["name"], "look_doux");
    assert_eq!(listed["presets"][0]["track"], "video");
    assert_eq!(listed["presets"][0]["effects"], json!(["gaussian_blur", "vignette"]));

    let steps = s.backend().history().done.len();
    call(&mut s, "apply_effect_preset", json!({ "name": "look_doux", "clip_ids": [b], "replace": true })).unwrap();
    assert_eq!(s.backend().history().done.len(), steps + 1, "un seul Ctrl+Z");
    let project = s.backend().project();
    let clip = project.clip(b).unwrap();
    let kinds: Vec<_> = clip.effects.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["gaussian_blur", "vignette"], "l'inversion est remplacée");
    assert_eq!(clip.effects[0].params["radius"], Param::Static(KValue::Number(6.0)));
    // Le clip ne dure qu'une seconde : la clé de 1,5 s est laissée de côté.
    match &clip.effects[1].params["amount"] {
        Param::Animated(keys) => assert_eq!(keys.len(), 1),
        other => panic!("{other:?}"),
    }

    // À la suite, sans remplacer : quatre effets.
    call(&mut s, "apply_effect_preset", json!({ "name": "look_doux", "clip_ids": [b] })).unwrap();
    assert_eq!(s.backend().project().clip(b).unwrap().effects.len(), 4);

    // Refus lisibles : piste audio, nom inconnu, nom invalide, clip sans effet.
    let audio = id(call(&mut s, "add_track", json!({ "kind": "audio" })).unwrap());
    let media = id(call(
        &mut s,
        "import_media",
        json!({ "path": dir.join("voix.wav"), "kind": "audio", "duration": 2.0, "has_audio": true }),
    )
    .unwrap());
    let sound =
        id(call(&mut s, "add_clip", json!({ "track_id": audio, "media_id": media, "start": 0.0, "duration": 2.0 }))
            .unwrap());
    let e = call(&mut s, "apply_effect_preset", json!({ "name": "look_doux", "clip_ids": [sound] })).unwrap_err();
    assert!(e.contains("piste vidéo"), "{e}");
    let e = call(&mut s, "apply_effect_preset", json!({ "name": "absent", "clip_ids": [b] })).unwrap_err();
    assert!(e.contains("look_doux"), "{e}");
    let e = call(&mut s, "save_effect_preset", json!({ "clip_id": a, "name": "Mon Look" })).unwrap_err();
    assert!(e.contains("minuscules"), "{e}");
    let e = call(&mut s, "save_effect_preset", json!({ "clip_id": sound, "name": "vide" })).unwrap_err();
    assert!(e.contains("aucun effet"), "{e}");
}
