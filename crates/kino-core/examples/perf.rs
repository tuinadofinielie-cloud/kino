//! Mesures de performance du cœur sur un projet de 500 clips.
//!
//! `cargo run --release -p kino-core --example perf`
//!
//! Le projet : 250 prises (image + son liés) sur deux pistes, chacune avec
//! un effet animé, une opacité animée et un repère, des transitions sur la
//! moitié des coupes, et quelques repères de séquence.

use kino_core::*;
use std::time::{Duration, Instant};

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn build() -> (Editor, Vec<Id>) {
    let mut ed = Editor::new(Project::new("perf"));
    let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let a = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let media = ed
        .apply(Command::ImportMedia {
            path: "C:/rushes/prise.mp4".into(),
            kind: MediaKind::Video,
            duration: Some(secs(3600.0)),
            width: Some(3840),
            height: Some(2160),
            fps: Some(Fps::new(25, 1)),
            has_audio: Some(true),
        })
        .unwrap()[0];
    let mut pictures = Vec::new();
    for i in 0..250 {
        let start = i as f64 * 4.0;
        let ids = ed
            .apply(Command::AddClip {
                track_id: v,
                media_id: Some(media),
                source_sequence_id: None,
                generator: None,
                start: secs(start),
                source_in: Some(secs(10.0 + start)),
                duration: Some(secs(4.0)),
                audio_track_id: Some(a),
            })
            .unwrap();
        let pic = ids[0];
        let fx = ed
            .apply(Command::AddEffect { clip_id: pic, kind: "color_grade".into(), params: Default::default() })
            .unwrap()[0];
        let mut batch = Vec::new();
        for (t, x) in [(0.0, 0.0), (2.0, 1.0), (4.0, 0.5)] {
            batch.push(Command::SetKeyframe {
                effect_id: fx,
                param: "amount".into(),
                time: secs(t),
                value: Value::Number(x),
                interp: Interp::Smooth,
            });
            batch.push(Command::SetClipKeyframe {
                clip_id: pic,
                prop: "opacity".into(),
                time: secs(t),
                value: Value::Number(x),
                interp: Interp::Linear,
            });
        }
        batch.push(Command::AddMarker {
            sequence_id: None,
            clip_id: Some(pic),
            time: secs(1.0),
            duration: Time::ZERO,
            name: format!("prise {i}"),
            note: String::new(),
            color: MarkerColor::Green,
        });
        ed.apply_batch(&batch).unwrap();
        if i > 0 && i % 2 == 0 {
            ed.apply(Command::AddTransition {
                clip_id: pictures[i - 1],
                kind: "cross_dissolve".into(),
                duration: secs(1.0),
                align: CutAlign::Center,
                params: Default::default(),
            })
            .unwrap();
        }
        pictures.push(pic);
    }
    for i in 0..20 {
        ed.apply(Command::AddMarker {
            sequence_id: None,
            clip_id: None,
            time: secs(i as f64 * 50.0),
            duration: Time::ZERO,
            name: format!("chapitre {i}"),
            note: String::new(),
            color: MarkerColor::Blue,
        })
        .unwrap();
    }
    (ed, pictures)
}

/// Durée moyenne d'une commande, appliquée puis annulée `n` fois.
fn measure(ed: &mut Editor, n: u32, cmd: impl Fn(u32) -> Command) -> Duration {
    let mut total = Duration::ZERO;
    for i in 0..n {
        let c = cmd(i);
        let t = Instant::now();
        ed.apply(c).unwrap();
        total += t.elapsed();
        ed.undo();
    }
    total / n
}

fn main() {
    let t = Instant::now();
    let (mut ed, pics) = build();
    let built = t.elapsed();
    let clips: usize = ed.project().main().tracks.iter().map(|t| t.clips.len()).sum();
    let transitions: usize = ed.project().main().tracks.iter().map(|t| t.transitions.len()).sum();
    println!("projet : {clips} clips, {transitions} transitions");
    println!("construction (≈ 1 300 commandes, chacune avec son undo) : {built:.1?}");

    let mid = pics[125];
    let rows = [
        (
            "move_clip (une prise liée)",
            measure(&mut ed, 50, |i| Command::MoveClip {
                clip_id: pics[249],
                track_id: None,
                start: secs(1000.0 + i as f64),
            }),
        ),
        (
            "trim_clip",
            measure(&mut ed, 50, |_| Command::TrimClip { clip_id: mid, start: None, end: Some(secs(503.0)) }),
        ),
        ("split_clip", measure(&mut ed, 50, |_| Command::SplitClip { clip_id: mid, at: secs(501.0) })),
        (
            "set_clip_keyframe",
            measure(&mut ed, 50, |i| Command::SetClipKeyframe {
                clip_id: mid,
                prop: "opacity".into(),
                time: secs(1.0),
                value: Value::Number(i as f64 / 50.0),
                interp: Interp::Linear,
            }),
        ),
        (
            "ripple_delete all_tracks",
            measure(&mut ed, 50, |_| Command::RippleDelete { clip_id: pics[10], all_tracks: true }),
        ),
        (
            "insert_clip all_tracks",
            measure(&mut ed, 50, |_| Command::InsertClip {
                track_id: ed_track(0),
                media_id: None,
                source_sequence_id: None,
                generator: Some(Generator::Text),
                start: secs(40.0),
                source_in: None,
                duration: Some(secs(2.0)),
                audio_track_id: None,
                all_tracks: true,
            }),
        ),
    ];
    println!("\n| commande (moyenne sur 50) | durée |\n|---|---|");
    for (name, d) in rows {
        println!("| {name} | {d:.2?} |");
    }

    let t = Instant::now();
    let json = ed.project().to_json();
    let written = t.elapsed();
    let t = Instant::now();
    let back = Project::from_json(&json).unwrap();
    let read = t.elapsed();
    assert_eq!(&back, ed.project());
    println!("\nfichier : {} Ko, écrit en {written:.1?}, relu en {read:.1?}", json.len() / 1024);
}

/// Identifiant de la piste vidéo : la première créée, toujours 2 dans ce projet.
fn ed_track(_: u32) -> Id {
    2
}
