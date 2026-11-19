//! Critère du jalon 6 : une animation de titre complète, faite uniquement par
//! les outils MCP (comme un agent), vérifiée sur les images rendues.
//! Un titre et un sous-titre sur un fond : le titre monte en apparaissant
//! (préréglage), ses lettres se resserrent (animation posée d'un coup), il
//! s'efface à la fin ; le sous-titre reçoit la même animation par
//! `paste_animation` et s'écrit à la machine.

use kino_agent::{skills, FileBackend, Server};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const W: u32 = 640;
const H: u32 = 360;
const BG: [u8; 4] = [20, 30, 60, 255];

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-titre").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn server(dir: &Path) -> Server<FileBackend> {
    // Une police connue : les mesures ne dépendent pas des polices de la machine.
    kino_render::text::add_font(epaint_default_fonts::HACK_REGULAR.to_vec());
    let project = dir.join("titre.kino");
    Server::new(FileBackend::open(&project, skills::dirs(Some(&project), None), &[]).unwrap())
        .with_presets_dir(dir.join("preréglages"))
}

fn call(s: &mut Server<FileBackend>, name: &str, args: Value) -> Result<Value, String> {
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": { "name": name, "arguments": args } });
    let reply = s.handle(&request).unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap().to_owned();
    if reply["result"]["isError"] == json!(true) {
        Err(text)
    } else {
        Ok(serde_json::from_str(&text).unwrap())
    }
}

fn ok(s: &mut Server<FileBackend>, name: &str, args: Value) -> Value {
    call(s, name, args).unwrap_or_else(|e| panic!("{name} : {e}"))
}

fn created(v: Value) -> Value {
    v["created_ids"][0].clone()
}

/// La boîte des pixels qui ne sont pas le fond dans une bande de lignes, et leur nombre.
struct Ink {
    bbox: Option<(u32, u32, u32, u32)>,
    pixels: usize,
    /// Le plus clair des pixels (0 à 255) : l'opacité du texte blanc.
    brightest: u8,
}

fn ink(dir: &Path, s: &mut Server<FileBackend>, time: f64, rows: std::ops::Range<u32>) -> Ink {
    let png = dir.join(format!("image-{time}.png"));
    ok(s, "render_frame", json!({ "time": time, "path": png }));
    let frame = kino_render::read_png(&png).unwrap();
    assert_eq!((frame.width, frame.height), (W, H));
    let mut found = Ink { bbox: None, pixels: 0, brightest: 0 };
    for y in rows {
        for x in 0..W {
            let p = frame.pixel(x, y);
            if p.iter().zip(BG).any(|(a, b)| a.abs_diff(b) > 12) {
                found.pixels += 1;
                found.brightest = found.brightest.max(p[0]);
                found.bbox = Some(match found.bbox {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
    }
    found
}

#[test]
fn a_complete_title_animation_through_mcp_tools_only() {
    let dir = dir("complet");
    let mut s = server(&dir);
    let main = ok(&mut s, "get_project", json!({}))["project"]["sequences"][0]["id"].clone();
    ok(&mut s, "set_sequence", json!({ "sequence_id": main, "width": W, "height": H }));

    // Le fond, puis le titre en haut et le sous-titre en bas, 4 s chacun.
    let back = created(ok(&mut s, "add_track", json!({ "kind": "video" })));
    let front = created(ok(&mut s, "add_track", json!({ "kind": "video" })));
    let solid =
        created(ok(&mut s, "add_clip", json!({ "track_id": back, "generator": "solid", "start": 0, "duration": 4 })));
    let color =
        |c: [u8; 4]| json!({ "r": c[0] as f64 / 255.0, "g": c[1] as f64 / 255.0, "b": c[2] as f64 / 255.0, "a": 1 });
    ok(&mut s, "set_clip_prop", json!({ "clip_id": solid, "name": "color", "value": color(BG) }));
    let title =
        created(ok(&mut s, "add_clip", json!({ "track_id": front, "generator": "text", "start": 0, "duration": 4 })));
    let lower = created(ok(&mut s, "add_track", json!({ "kind": "video" })));
    let subtitle =
        created(ok(&mut s, "add_clip", json!({ "track_id": lower, "generator": "text", "start": 0, "duration": 4 })));
    ok(
        &mut s,
        "batch",
        json!({ "commands": [
            { "type": "set_clip_prop", "clip_id": title, "name": "text", "value": "KINO" },
            { "type": "set_clip_prop", "clip_id": title, "name": "font", "value": "Hack" },
            { "type": "set_clip_prop", "clip_id": title, "name": "font_size", "value": 96 },
            { "type": "set_clip_prop", "clip_id": title, "name": "position", "value": { "x": 0, "y": -60 } },
            { "type": "set_clip_prop", "clip_id": subtitle, "name": "text", "value": "UN FILM D'ESSAI" },
            { "type": "set_clip_prop", "clip_id": subtitle, "name": "font", "value": "Hack" },
            { "type": "set_clip_prop", "clip_id": subtitle, "name": "font_size", "value": 36 },
            { "type": "set_clip_prop", "clip_id": subtitle, "name": "position", "value": { "x": 0, "y": 90 } },
        ] }),
    );

    // L'animation : montée et apparition (préréglage), lettres qui se resserrent, effacement à la fin.
    let presets = ok(&mut s, "list_animation_presets", json!({}));
    let names: Vec<&str> = presets["presets"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    for wanted in ["fade_in", "fade_out", "rise_in", "pop_in", "typewriter", "slide_in_left"] {
        assert!(names.contains(&wanted), "{wanted} dans {names:?}");
    }
    ok(&mut s, "apply_animation_preset", json!({ "clip_ids": [title], "preset": "rise_in", "duration": 1.0 }));
    ok(
        &mut s,
        "set_clip_animation",
        json!({ "clip_id": title, "prop": "letter_spacing", "keys": [
            { "time": 0, "value": 30, "interp": "ease_out" },
            { "time": 1.5, "value": 0 },
        ] }),
    );
    ok(&mut s, "apply_animation_preset", json!({ "clip_ids": [title], "preset": "fade_out" }));
    // Le sous-titre : la même opacité (sa position reste la sienne), puis la machine à écrire.
    ok(&mut s, "paste_animation", json!({ "from_clip_id": title, "to_clip_ids": [subtitle], "props": ["opacity"] }));
    ok(&mut s, "apply_animation_preset", json!({ "clip_ids": [subtitle], "preset": "typewriter", "duration": 2.0 }));

    let top = 0..H / 2 + 10;
    let bottom = H / 2 + 30..H;

    // À 0 s : rien (opacité nulle).
    assert_eq!(ink(&dir, &mut s, 0.0, 0..H).pixels, 0, "rien au début");
    // Pendant la montée : le titre est là mais pâle, plus bas et plus large qu'à la fin.
    let rising = ink(&dir, &mut s, 0.3, top.clone());
    let settled = ink(&dir, &mut s, 2.0, top.clone());
    let (r, f) = (rising.bbox.expect("titre pendant la montée"), settled.bbox.expect("titre posé"));
    assert!(rising.brightest < settled.brightest, "pâle puis plein : {} < {}", rising.brightest, settled.brightest);
    assert!(settled.brightest > 240, "blanc une fois posé");
    assert!(r.1 > f.1 + 5, "plus bas pendant la montée : {} contre {}", r.1, f.1);
    assert!(r.2 - r.0 > f.2 - f.0 + 20, "lettres plus écartées au début : {} contre {}", r.2 - r.0, f.2 - f.0);
    // Posé : centré à 60 px au-dessus du milieu.
    let center = ((f.0 + f.2) / 2, (f.1 + f.3) / 2);
    assert!(center.0.abs_diff(W / 2) <= 3, "centré : {center:?}");
    assert!(center.1.abs_diff(H / 2 - 60) <= 10, "à sa place : {center:?}");

    // Le sous-titre s'écrit : moitié des lettres à 1 s, toutes à 2,5 s.
    let half = ink(&dir, &mut s, 1.0, bottom.clone());
    let full = ink(&dir, &mut s, 2.5, bottom.clone());
    let (h, a) = (half.bbox.expect("début du sous-titre"), full.bbox.expect("sous-titre entier"));
    assert_eq!(h.0, a.0, "écrit depuis la gauche, sans bouger");
    assert!(h.2 < a.0 + (a.2 - a.0) * 2 / 3, "à peu près la moitié écrite : {h:?} sur {a:?}");

    // À la fin : il s'efface (la dernière image du clip, à 3,967 s, est presque au fond).
    let fading = ink(&dir, &mut s, 3.75, top.clone());
    assert!(fading.brightest < settled.brightest - 40, "s'efface : {}", fading.brightest);
    assert!(ink(&dir, &mut s, 3.99, top.clone()).brightest < 100, "presque effacé");

    // Chaque appel d'animation est une seule étape d'annulation, au nom de l'agent.
    let history = ok(&mut s, "get_history", json!({}));
    let done = history["done"].as_array().unwrap();
    let last = &done[done.len() - 1];
    assert_eq!(last["commands"], json!(["set_clip_animation"]), "machine à écrire : une étape");
    ok(&mut s, "undo", json!({}));
    assert!(ink(&dir, &mut s, 1.0, bottom).bbox.unwrap().2 >= a.2 - 2, "sans la machine à écrire, tout est là");
}

#[test]
fn presets_and_paste_say_what_goes_wrong() {
    let dir = dir("erreurs");
    let mut s = server(&dir);
    let track = created(ok(&mut s, "add_track", json!({ "kind": "video" })));
    let solid =
        created(ok(&mut s, "add_clip", json!({ "track_id": track, "generator": "solid", "start": 0, "duration": 2 })));
    let e = call(&mut s, "apply_animation_preset", json!({ "clip_ids": [solid], "preset": "inconnu" })).unwrap_err();
    assert!(e.contains("inconnu") && e.contains("fade_in"), "{e}");
    let e = call(&mut s, "apply_animation_preset", json!({ "clip_ids": [solid], "preset": "typewriter" })).unwrap_err();
    assert!(e.contains("reveal"), "la machine à écrire ne va que sur un texte : {e}");
    let e = call(&mut s, "apply_animation_preset", json!({ "clip_ids": [], "preset": "fade_in" })).unwrap_err();
    assert!(e.contains("clip_ids"), "{e}");
    let e = call(&mut s, "paste_animation", json!({ "from_clip_id": solid, "to_clip_ids": [solid] })).unwrap_err();
    assert!(e.contains("rien à coller"), "{e}");

    // Plus long que le clip : ramené à sa durée. fade_in puis fade_out se cumulent.
    ok(&mut s, "apply_animation_preset", json!({ "clip_id": solid, "preset": "fade_in", "duration": 1.0 }));
    ok(&mut s, "apply_animation_preset", json!({ "clip_id": solid, "preset": "fade_out", "duration": 0.5 }));
    let project = ok(&mut s, "get_project", json!({}));
    let keys = &project["project"]["sequences"][0]["tracks"][0]["clips"][0]["props"]["opacity"];
    let times: Vec<f64> = keys.as_array().unwrap().iter().map(|k| k["time"].as_f64().unwrap()).collect();
    assert_eq!(times, [0.0, 1.0, 1.5, 2.0], "{keys}");

    // Un préréglage de l'utilisateur ; un nom d'intégré est refusé.
    let presets = dir.join("preréglages");
    std::fs::create_dir_all(&presets).unwrap();
    std::fs::write(
        presets.join("clignote.json"),
        r#"{"label": "Clignote", "description": "Éteint puis rallumé.", "place": "whole",
            "keys": {"opacity": [{"t": 0, "offset": 0, "interp": "hold"}, {"t": 0.5, "value": 0, "interp": "hold"}, {"t": 1, "offset": 0}]}}"#,
    )
    .unwrap();
    std::fs::write(
        presets.join("fade_in.json"),
        r#"{"label": "x", "duration": 1, "keys": {"opacity": [{"t": 0, "value": 1}]}}"#,
    )
    .unwrap();
    let listed = ok(&mut s, "list_animation_presets", json!({}));
    let mine = listed["presets"].as_array().unwrap().iter().find(|p| p["name"] == "clignote").expect("listé");
    assert_eq!(mine["builtin"], false);
    assert!(listed["problems"][0].as_str().unwrap().contains("fade_in"));
    ok(&mut s, "apply_animation_preset", json!({ "clip_id": solid, "preset": "clignote" }));
}
