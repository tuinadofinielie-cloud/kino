//! Les budgets de performance et la mémoire de l'undo (principes 6 et 10).
//!
//! `cargo run --release -p kino-app --example mesures` : construit un projet de
//! 500 clips, mesure, compare aux budgets, et sort en erreur si l'un est
//! dépassé. Les résultats de référence sont notés dans `docs/MESURES.md` ; une
//! régression de plus de 20 % se corrige avant d'avancer.
//!
//! Mémoire : un allocateur qui compte les octets vivants. Temps : médiane de
//! plusieurs essais, après un tour de chauffe.

use kino_core::*;
use kino_session::{Event, Options, Session};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

/// Compte les octets alloués et pas encore rendus.
struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);

// SAFETY : on délègue tout à l'allocateur du système, en tenant un compte à côté.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LIVE.fetch_add(new_size as isize - layout.size() as isize, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn live() -> isize {
    LIVE.load(Ordering::Relaxed)
}

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Médiane de `runs` essais de `f`, après un essai de chauffe.
fn median(runs: usize, mut f: impl FnMut()) -> Duration {
    f();
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    times.sort();
    times[runs / 2]
}

/// Un projet réaliste de 500 clips : 40 prises (image et son liés), 200 clips
/// vidéo dont la moitié avec un effet, leurs 200 sons, 100 titres en couleur
/// unie avec une opacité animée.
fn big_project() -> Editor {
    let mut ed = Editor::new(Project::new("Cinq cents clips"));
    let mut media = Vec::new();
    for i in 0..40 {
        media.push(
            ed.apply(Command::ImportMedia {
                path: format!("rushes/prise_{i:02}.mp4"),
                kind: MediaKind::Video,
                duration: Some(secs(60.0)),
                width: Some(1920),
                height: Some(1080),
                fps: Some(Fps::new(25, 1)),
                has_audio: Some(true),
            })
            .unwrap()[0],
        );
    }
    let track = |ed: &mut Editor, kind, name: &str| {
        ed.apply(Command::AddTrack { sequence_id: None, kind, name: Some(name.into()) }).unwrap()[0]
    };
    let (v1, v2, a1) = (
        track(&mut ed, TrackKind::Video, "V1"),
        track(&mut ed, TrackKind::Video, "V2"),
        track(&mut ed, TrackKind::Audio, "A1"),
    );
    for i in 0..200 {
        let clip = ed
            .apply(Command::AddClip {
                track_id: v1,
                media_id: Some(media[i % media.len()]),
                source_sequence_id: None,
                generator: None,
                start: secs(i as f64 * 2.0),
                source_in: Some(secs((i % 20) as f64)),
                duration: Some(secs(2.0)),
                audio_track_id: Some(a1),
            })
            .unwrap()[0];
        if i % 2 == 0 {
            let mut params = std::collections::BTreeMap::new();
            params.insert("brightness".to_owned(), Value::Number(0.1));
            ed.apply(Command::AddEffect { clip_id: clip, kind: "brightness_contrast".into(), params }).unwrap();
        }
    }
    for i in 0..100 {
        let clip = ed
            .apply(Command::AddClip {
                track_id: v2,
                media_id: None,
                source_sequence_id: None,
                generator: Some(Generator::Solid),
                start: secs(i as f64 * 4.0),
                source_in: None,
                duration: Some(secs(2.0)),
                audio_track_id: None,
            })
            .unwrap()[0];
        for (t, v) in [(0.0, 0.0), (0.5, 1.0), (1.5, 1.0), (2.0, 0.0)] {
            ed.apply(Command::SetClipKeyframe {
                clip_id: clip,
                prop: "opacity".into(),
                time: secs(t),
                value: Value::Number(v),
                interp: Interp::default(),
            })
            .unwrap();
        }
    }
    let clips: usize = ed.project().main().tracks.iter().map(|t| t.clips.len()).sum();
    assert_eq!(clips, 500, "le projet de mesure doit avoir 500 clips");
    // L'historique de construction ne compte pas dans les mesures.
    Editor::new(ed.project().clone())
}

/// L'image de la mesure de rendu : fond uni, carré tourné et transparent,
/// calque d'effets avec un flou gaussien puis luminosité/contraste.
fn render_project() -> Project {
    let mut ed = Editor::new(Project::new("Rendu"));
    let layer = |ed: &mut Editor, generator| {
        let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
        ed.apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(generator),
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0]
    };
    let background = layer(&mut ed, Generator::Solid);
    let square = layer(&mut ed, Generator::Solid);
    let adjustment = layer(&mut ed, Generator::Adjustment);
    let set = |ed: &mut Editor, clip, name: &str, value| {
        ed.apply(Command::SetClipProp { clip_id: clip, name: name.into(), value }).unwrap();
    };
    set(&mut ed, background, "color", Value::Color(Color { r: 0.1, g: 0.2, b: 0.5, a: 1.0 }));
    set(&mut ed, square, "color", Value::Color(Color { r: 0.9, g: 0.5, b: 0.1, a: 1.0 }));
    set(&mut ed, square, "opacity", Value::Number(0.7));
    set(&mut ed, square, "scale", Value::Point(Point { x: 0.5, y: 0.5 }));
    set(&mut ed, square, "rotation", Value::Number(20.0));
    let mut blur = std::collections::BTreeMap::new();
    blur.insert("radius".to_owned(), Value::Number(12.0));
    ed.apply(Command::AddEffect { clip_id: adjustment, kind: "gaussian_blur".into(), params: blur }).unwrap();
    ed.apply(Command::AddEffect {
        clip_id: adjustment,
        kind: "brightness_contrast".into(),
        params: Default::default(),
    })
    .unwrap();
    ed.project().clone()
}

/// Les fonctions du jalon 6 sur une image 1080p : un titre animé (`reveal`,
/// rastérisé à chaque image), un calque qui traverse l'image avec le flou de
/// mouvement (180°), un calque sous un masque ellipse au contour progressif.
fn jalon6_projects() -> Vec<(&'static str, Project)> {
    let base = |ed: &mut Editor, generator| {
        let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
        ed.apply(Command::AddClip {
            track_id: track,
            media_id: None,
            source_sequence_id: None,
            generator: Some(generator),
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0]
    };
    let set = |ed: &mut Editor, clip, name: &str, value| {
        ed.apply(Command::SetClipProp { clip_id: clip, name: name.into(), value }).unwrap();
    };
    let animate = |ed: &mut Editor, clip, prop: &str, keys: [(f64, Value); 2]| {
        let keys =
            keys.into_iter().map(|(t, value)| Keyframe { time: secs(t), value, interp: Interp::Linear }).collect();
        ed.apply(Command::SetClipAnimation { clip_id: clip, prop: prop.into(), keys }).unwrap();
    };
    let mut out = Vec::new();

    let mut ed = Editor::new(Project::new("Titre"));
    base(&mut ed, Generator::Solid);
    let title = base(&mut ed, Generator::Text);
    set(&mut ed, title, "text", Value::Text("Un titre qui s'écrit\nlettre après lettre".into()));
    set(&mut ed, title, "font_size", Value::Number(120.0));
    set(&mut ed, title, "outline_width", Value::Number(6.0));
    animate(&mut ed, title, "reveal", [(0.0, Value::Number(0.0)), (4.0, Value::Number(1.0))]);
    out.push(("Image 1080p : titre animé (reveal, contour), refait à chaque image", ed.project().clone()));

    let mut ed = Editor::new(Project::new("Flou de mouvement"));
    base(&mut ed, Generator::Solid);
    let square = base(&mut ed, Generator::Solid);
    set(&mut ed, square, "color", Value::Color(Color { r: 0.9, g: 0.5, b: 0.1, a: 1.0 }));
    set(&mut ed, square, "scale", Value::Point(Point { x: 0.2, y: 0.2 }));
    set(&mut ed, square, "motion_blur", Value::Number(180.0));
    let p = |x| Value::Point(Point { x, y: 0.0 });
    animate(&mut ed, square, "position", [(0.0, p(-900.0)), (1.0, p(900.0))]);
    out.push(("Image 1080p : calque rapide, flou de mouvement 180°", ed.project().clone()));

    let mut ed = Editor::new(Project::new("Masque"));
    base(&mut ed, Generator::Solid);
    let layer = base(&mut ed, Generator::Solid);
    set(&mut ed, layer, "color", Value::Color(Color { r: 0.2, g: 0.8, b: 0.4, a: 1.0 }));
    let props = [
        ("size".to_string(), Value::Point(Point { x: 900.0, y: 600.0 })),
        ("feather".to_string(), Value::Number(60.0)),
    ];
    ed.apply(Command::AddMask {
        clip_id: layer,
        shape: MaskShape::Ellipse,
        mode: MaskMode::Add,
        inverted: false,
        props: props.into_iter().collect(),
    })
    .unwrap();
    out.push(("Image 1080p : masque ellipse, contour progressif 60 px", ed.project().clone()));
    out
}

/// Une source de son fabriquée : un la avec un souffle, partout.
struct Tone;

impl kino_render::SoundSource for Tone {
    fn sound(&mut self, _: &Media, first: i64, frames: usize, rate: u32) -> Result<Vec<f32>, String> {
        Ok((first..first + frames as i64)
            .flat_map(|n| {
                let v = 0.5 * (n as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin()
                    + 0.01 * ((n.wrapping_mul(2_654_435_761) % 1000) as f32 / 500.0 - 1.0);
                [v, v]
            })
            .collect())
    }
}

/// Une piste audio de 10 s avec toute la chaîne d'effets audio.
fn audio_project() -> Project {
    let mut ed = Editor::new(Project::new("Son"));
    let media = ed
        .apply(Command::ImportMedia {
            path: "son.wav".into(),
            kind: MediaKind::Audio,
            duration: Some(secs(10.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let clip = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(10.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    for kind in ["equalizer", "compressor", "denoise", "fade"] {
        let mut params = std::collections::BTreeMap::new();
        if kind == "equalizer" {
            params.insert("low_gain".to_string(), Value::Number(-6.0));
            params.insert("mid_gain".to_string(), Value::Number(3.0));
        }
        ed.apply(Command::AddEffect { clip_id: clip, kind: kind.into(), params }).unwrap();
    }
    ed.project().clone()
}

struct Line {
    what: &'static str,
    value: String,
    budget: String,
    ok: bool,
}

fn main() {
    if cfg!(debug_assertions) {
        eprintln!("Attention : mesures sans optimisation. Lancer avec --release.");
    }
    let mut lines = Vec::new();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let mo = |b: isize| b as f64 / (1024.0 * 1024.0);

    // --- Mémoire de l'undo -------------------------------------------------
    let ed = big_project();
    let before = live();
    let copy = ed.project().clone();
    let step = live() - before;
    drop(copy);
    lines.push(Line {
        what: "Une étape d'undo (copie du projet de 500 clips)",
        value: format!("{:.0} Ko", step as f64 / 1024.0),
        budget: "quelques Mo".into(),
        ok: mo(step) < 2.0,
    });
    let mut ed = ed;
    let first = ed.project().main().tracks[0].clips[0].id;
    let before = live();
    for i in 0..UNDO_LIMIT {
        ed.apply(Command::SetClipProp {
            clip_id: first,
            name: "opacity".into(),
            value: Value::Number(i as f64 / 1000.0),
        })
        .unwrap();
    }
    let history = live() - before;
    lines.push(Line {
        what: "Historique plein (200 étapes)",
        value: format!("{:.1} Mo", mo(history)),
        budget: "< 400 Mo".into(),
        ok: mo(history) < 400.0,
    });

    // --- Ouverture et enregistrement -----------------------------------------
    let dir = std::env::temp_dir().join(format!("kino-mesures-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cinq-cents.kino");
    let save = median(5, || ed.save(&path).unwrap());
    let size = std::fs::metadata(&path).unwrap().len();
    let open = median(5, || {
        Editor::load(&path).unwrap();
    });
    lines.push(Line {
        what: "Ouvrir le projet (500 clips)",
        value: format!("{:.1} ms ({} Ko)", ms(open), size / 1024),
        budget: "< 1000 ms".into(),
        ok: ms(open) < 1000.0,
    });
    lines.push(Line {
        what: "Enregistrer le projet",
        value: format!("{:.1} ms", ms(save)),
        budget: "—".into(),
        ok: true,
    });

    // --- Une commande ----------------------------------------------------------
    let mut ed = Editor::load(&path).unwrap();
    let clip = ed.project().main().tracks[0].clips[100].id;
    let mut x = 0.0;
    let command = median(101, || {
        x += 0.001;
        ed.apply(Command::SetClipProp { clip_id: clip, name: "opacity".into(), value: Value::Number(x) }).unwrap();
    });
    lines.push(Line {
        what: "Appliquer une commande (Editor)",
        value: format!("{:.2} ms", ms(command)),
        budget: "< 5 ms".into(),
        ok: ms(command) < 5.0,
    });
    // À travers la session : requête, application, nouvel instantané reçu.
    let (mut session, _) = Session::new(ed.project().clone(), None, Options::default());
    let round = median(51, || {
        x += 0.001;
        session.apply(vec![Command::SetClipProp { clip_id: clip, name: "opacity".into(), value: Value::Number(x) }]);
        loop {
            match session.wait(Duration::from_secs(5)).expect("pas de réponse de la session") {
                Event::Changed(_) => break,
                Event::Refused { message, .. } => panic!("{message}"),
                _ => {}
            }
        }
    });
    session.close();
    lines.push(Line {
        what: "Commande par la session, instantané reçu",
        value: format!("{:.2} ms", ms(round)),
        budget: "< 5 ms".into(),
        ok: ms(round) < 5.0,
    });
    let _ = std::fs::remove_dir_all(&dir);

    // --- Rendu 1080p et interface ------------------------------------------------
    match kino_render::Gpu::new() {
        Ok(gpu) => {
            let gpu = std::sync::Arc::new(gpu);
            // Une image de l'interface (calcul et mise en page, côté processeur)
            // avec les 500 clips dans la timeline, la visionneuse au travail.
            let (session, snapshot) = Session::new(ed.project().clone(), None, Options::default());
            let app =
                kino_app::KinoApp::new(session, snapshot, std::sync::Arc::clone(&gpu), None, kino_app::i18n::Lang::Fr);
            let mut harness = egui_kittest::Harness::builder()
                .with_size([1600.0, 900.0])
                .with_context_setup(kino_app::theme::apply)
                .build_ui_state(|ui, app: &mut kino_app::KinoApp| app.show(ui), app);
            for _ in 0..10 {
                harness.step();
            }
            let mut all = vec![];
            for clip in ed.project().main().tracks.iter().flat_map(|t| t.clips.iter()).take(40) {
                all.push(clip.id);
            }
            harness.state_mut().timeline_mut().set_selection(all);
            let frame = median(61, || harness.step());
            lines.push(Line {
                what: "Image de l'interface, 500 clips visibles",
                value: format!("{:.2} ms", ms(frame)),
                budget: "< 16 ms".into(),
                ok: ms(frame) < 16.0,
            });
            drop(harness);

            let (effects, _) = kino_render::EffectRegistry::builtin();
            let project = render_project();
            let seq = project.main().id;
            let mut frames = kino_render::MediaFrames::new(64 << 20);
            for (scale, what, budget) in
                [(1.0, "Image 1080p composée (4 calques, flou)", 16.0), (0.5, "Même image en aperçu moitié", 16.0)]
            {
                let mut t = 0.0;
                let time = median(31, || {
                    t += 1.0 / 30.0;
                    let rendered =
                        kino_render::render_sequence(&gpu, &project, &effects, seq, secs(t), scale, &mut frames)
                            .unwrap();
                    assert!(rendered.warnings.is_empty(), "{:?}", rendered.warnings);
                    gpu.finish().unwrap();
                });
                lines.push(Line {
                    what,
                    value: format!("{:.2} ms ({})", ms(time), gpu.adapter()),
                    budget: format!("< {budget} ms"),
                    ok: ms(time) < budget,
                });
            }
            for (what, project) in jalon6_projects() {
                let seq = project.main().id;
                let mut t = 0.0;
                let time = median(31, || {
                    t += 1.0 / 30.0;
                    kino_render::render_sequence(&gpu, &project, &effects, seq, secs(t % 4.0), 1.0, &mut frames)
                        .unwrap();
                    gpu.finish().unwrap();
                });
                lines.push(Line {
                    what,
                    value: format!("{:.2} ms ({})", ms(time), gpu.adapter()),
                    budget: "< 16 ms".into(),
                    ok: ms(time) < 16.0,
                });
            }
        }
        Err(e) => eprintln!("Pas de carte graphique, rendu non mesuré : {e}"),
    }

    // --- Son : la chaîne d'effets audio ---------------------------------------------
    // Une seconde de son traitée d'un coup (ce que fait la lecture une fois par seconde, la mémoire des morceaux
    // servant entre deux) : le contexte du compresseur (cinq constantes de temps) et de la réduction de bruit compris.
    let project = audio_project();
    let seq = project.main().id;
    let mut k = 0;
    let audio = median(9, || {
        k += 1;
        kino_render::mix_sequence(&project, seq, (k % 8) * 48_000, 48_000, 48_000, &mut Tone).unwrap();
    });
    lines.push(Line {
        what: "Son : 1 s traitée (égaliseur, compresseur, réduction de bruit, fondus)",
        value: format!("{:.1} ms", ms(audio)),
        budget: "< 250 ms (un quart du temps réel)".into(),
        ok: ms(audio) < 250.0,
    });

    // --- Suivi d'un point ------------------------------------------------------------
    let (w, h) = (1920usize, 1080usize);
    let scene = |dx: f64| {
        let data = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f64 - dx, (i / w) as f64);
                (0.5 + 0.2 * (0.05 * x).sin() * (0.07 * y).cos() + 0.1 * (0.31 * x + 0.17 * y).sin()) as f32
            })
            .collect();
        kino_analysis::Gray::new(w, h, data)
    };
    let frames: Vec<_> = (0..8).map(|i| scene(i as f64 * 3.0)).collect();
    let options = kino_analysis::TrackerOptions::default();
    let mut i = 0;
    let mut tracker = kino_analysis::Tracker::new(&frames[0], 960.0, 540.0, options).unwrap();
    let track = median(7, || {
        i = (i + 1) % frames.len();
        if i == 0 {
            tracker = kino_analysis::Tracker::new(&frames[0], 960.0, 540.0, options).unwrap();
        } else {
            tracker.step(&frames[i]);
        }
    });
    lines.push(Line {
        what: "Suivi : une image 1080p (motif 31 px, recherche ±32 px)",
        value: format!("{:.2} ms", ms(track)),
        budget: "< 33 ms (temps réel à 30 i/s)".into(),
        ok: ms(track) < 33.0,
    });

    // --- Jalon 7 : silences, plans, recadrage ------------------------------------------
    // Les silences : l'analyse seule (le mixage est mesuré plus haut), sur une minute de stéréo à 48 kHz.
    let minute: Vec<f32> = (0..60 * 48_000)
        .flat_map(|n| {
            let speaking = (n / 48_000) % 3 != 2;
            let x = if speaking { 0.4 * (n as f32 * 0.0576).sin() } else { 0.0005 };
            [x, x]
        })
        .collect();
    let silences = median(5, || {
        let _ = kino_analysis::silence::silences(&minute, 48_000, 2, Default::default());
    });
    lines.push(Line {
        what: "Silences : une minute de son analysée",
        value: format!("{:.0} ms", ms(silences)),
        budget: "< 1000 ms".into(),
        ok: ms(silences) < 1000.0,
    });
    // Les plans et le sujet : 20 s de vidéo 1080p décodées par ffmpeg à 64×36.
    let dir = std::env::temp_dir().join("kino-mesures");
    let _ = std::fs::create_dir_all(&dir);
    let clip = dir.join("plans-1080p.mp4");
    if !clip.exists() {
        let ok = std::process::Command::new(kino_media::ffmpeg())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=20"])
            .args(["-c:v", "mpeg4", "-q:v", "5"])
            .arg(&clip)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("ffmpeg n'a pas pu fabriquer la vidéo de mesure : plans et recadrage non mesurés");
        }
    }
    if clip.exists() {
        let mut ed = Editor::new(Project::new("mesure jalon 7"));
        let main = ed.project().main().id;
        let v = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
        let info = kino_media::probe(&clip).unwrap();
        let media = ed
            .apply(Command::ImportMedia {
                path: clip.display().to_string(),
                kind: MediaKind::Video,
                duration: info.duration,
                width: info.width,
                height: info.height,
                fps: info.fps,
                has_audio: Some(false),
            })
            .unwrap()[0];
        ed.apply(Command::AddClip {
            track_id: v,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(20.0)),
            audio_track_id: None,
        })
        .unwrap();
        let project = ed.project().clone();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let started = std::time::Instant::now();
        kino_analysis::scene::sequence_cuts(&project, main, Default::default(), &stop, &mut |_| {}).unwrap();
        let cuts = started.elapsed();
        lines.push(Line {
            what: "Plans : 20 s de vidéo 1080p (600 images)",
            value: format!("{:.1} s", cuts.as_secs_f64()),
            budget: "< 20 s (plus vite que la lecture)".into(),
            ok: cuts.as_secs_f64() < 20.0,
        });
        let started = std::time::Instant::now();
        kino_analysis::reframe::subject_track(&project, main, Default::default(), &stop, &mut |_| {}).unwrap();
        let subject = started.elapsed();
        lines.push(Line {
            what: "Recadrage : sujet suivi sur 20 s de vidéo 1080p",
            value: format!("{:.1} s", subject.as_secs_f64()),
            budget: "< 20 s".into(),
            ok: subject.as_secs_f64() < 20.0,
        });
    }

    // --- Tableau -----------------------------------------------------------------
    println!("| Mesure | Résultat | Budget | |");
    println!("|---|---|---|---|");
    for l in &lines {
        println!("| {} | {} | {} | {} |", l.what, l.value, l.budget, if l.ok { "ok" } else { "DÉPASSÉ" });
    }
    if lines.iter().any(|l| !l.ok) {
        std::process::exit(1);
    }
}
