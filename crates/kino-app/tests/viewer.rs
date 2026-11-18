//! La visionneuse : rendu dans son fil, dernière demande seulement, aperçu
//! réduit, avertissements, timecode.

use kino_app::viewer::{timecode, Job, Outcome, Preview, Viewer};
use kino_core::*;
use kino_render::{EffectRegistry, Gpu};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

fn gpu() -> Arc<Gpu> {
    static GPU: OnceLock<Arc<Gpu>> = OnceLock::new();
    Arc::clone(GPU.get_or_init(|| Arc::new(Gpu::new().expect("le rendu a besoin d'une carte graphique"))))
}

fn viewer() -> Viewer {
    let (effects, problems) = EffectRegistry::builtin();
    assert!(problems.is_empty(), "{problems:?}");
    Viewer::start(gpu(), kino_render::Effects::new(effects), true, Box::new(|| {}))
}

/// Une couleur unie de 0 à 2 s, puis un média absent de 2 à 4 s.
fn project() -> Arc<Project> {
    let mut ed = Editor::new(Project::new("essai"));
    let ids = ed
        .apply_batch(&[
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None },
            Command::ImportMedia {
                path: "absent/introuvable.mp4".into(),
                kind: MediaKind::Video,
                duration: Some(Time::from_secs(10.0)),
                width: Some(1920),
                height: Some(1080),
                fps: Some(Fps::new(25, 1)),
                has_audio: Some(false),
            },
        ])
        .unwrap();
    let clip = |generator, media_id, start: f64| Command::AddClip {
        track_id: ids[0],
        media_id,
        source_sequence_id: None,
        generator,
        start: Time::from_secs(start),
        source_in: None,
        duration: Some(Time::from_secs(2.0)),
        audio_track_id: None,
    };
    let solid = ed.apply(clip(Some(Generator::Solid), None, 0.0)).unwrap()[0];
    ed.apply(clip(None, Some(ids[1]), 2.0)).unwrap();
    let red = Value::Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
    ed.apply(Command::SetClipProp { clip_id: solid, name: "color".into(), value: red }).unwrap();
    Arc::new(ed.project().clone())
}

fn job(project: &Arc<Project>, revision: u64, at: f64, preview: Preview) -> Job {
    Job {
        project: Arc::clone(project),
        revision,
        sequence_id: project.main().id,
        at: Time::from_secs(at),
        preview,
        proxies: None,
    }
}

fn next(viewer: &Viewer) -> kino_app::viewer::Shown {
    match viewer.wait(Duration::from_secs(20)) {
        Some(Outcome::Shown(shown)) => shown,
        Some(Outcome::Failed { message, .. }) => panic!("rendu refusé : {message}"),
        None => panic!("pas d'image"),
    }
}

fn pixel(shown: &kino_app::viewer::Shown, x: u32, y: u32) -> [u8; 4] {
    let p = shown.pixels.as_ref().expect("pixels demandés");
    let i = ((y * shown.image.width + x) * 4) as usize;
    [p[i], p[i + 1], p[i + 2], p[i + 3]]
}

#[test]
fn renders_the_playhead_frame() {
    let project = project();
    let mut viewer = viewer();
    viewer.request(job(&project, 1, 0.5, Preview::Full));
    let shown = next(&viewer);
    assert_eq!((shown.image.width, shown.image.height), (1920, 1080));
    assert_eq!(pixel(&shown, 960, 540), [255, 0, 0, 255]);
    assert!(shown.warnings.is_empty(), "{:?}", shown.warnings);

    // Aperçu au quart : l'image est quatre fois plus petite de côté.
    viewer.request(job(&project, 1, 0.5, Preview::Quarter));
    let shown = next(&viewer);
    assert_eq!((shown.image.width, shown.image.height), (480, 270));
    assert_eq!(pixel(&shown, 240, 135), [255, 0, 0, 255]);
}

#[test]
fn a_missing_file_is_a_warning_not_a_failure() {
    let project = project();
    let mut viewer = viewer();
    viewer.request(job(&project, 1, 3.0, Preview::Quarter));
    let shown = next(&viewer);
    assert_eq!(pixel(&shown, 10, 10), [0, 0, 0, 255], "le clip illisible est sauté");
    assert!(shown.warnings.iter().any(|w| w.contains("introuvable.mp4")), "{:?}", shown.warnings);
}

#[test]
fn only_the_latest_request_is_rendered() {
    let project = project();
    let mut viewer = viewer();
    // Le même travail deux fois : une seule demande part.
    viewer.request(job(&project, 1, 0.0, Preview::Quarter));
    viewer.request(job(&project, 1, 0.0, Preview::Quarter));
    next(&viewer);
    assert!(viewer.wait(Duration::from_millis(300)).is_none(), "demande en double rendue");

    // Une rafale : la dernière est rendue, et au plus une autre (celle qui était
    // en cours quand les suivantes sont arrivées).
    for i in 0..40 {
        viewer.request(job(&project, 2, i as f64 * 0.04, Preview::Quarter));
    }
    let mut rendered = Vec::new();
    while let Some(Outcome::Shown(shown)) = viewer.wait(Duration::from_millis(1500)) {
        rendered.push(shown.job.at);
    }
    assert_eq!(rendered.last(), Some(&Time::from_secs(39.0 * 0.04)));
    assert!(rendered.len() <= 3, "{} images rendues sur 40 demandes", rendered.len());
}

#[test]
fn timecodes() {
    let fps = Fps::new(25, 1);
    assert_eq!(timecode(Time::ZERO, fps), "00:00:00:00");
    assert_eq!(timecode(fps.frames_to_time(25 * 3661 + 24), fps), "01:01:01:24");
    // 29,97 : compté à 30 images par seconde.
    let ntsc = Fps::new(30000, 1001);
    assert_eq!(timecode(ntsc.frames_to_time(30), ntsc), "00:00:01:00");
    assert_eq!(timecode(Time(-5), fps), "00:00:00:00");
}

/// Un effet remplacé (par un agent) refait l'image, même sans changement du projet.
#[test]
fn a_replaced_effect_registry_renders_the_same_frame_again() {
    let mut ed = Editor::new((*project()).clone());
    let solid = ed.project().main().tracks[0].clips[0].id;
    ed.apply(Command::AddEffect { clip_id: solid, kind: "peinture".into(), params: Default::default() }).unwrap();
    let project = Arc::new(ed.project().clone());

    let (registry, _) = EffectRegistry::builtin();
    let effects = kino_render::Effects::new(registry);
    let mut viewer = Viewer::start(gpu(), Arc::clone(&effects), true, Box::new(|| {}));
    let wanted = job(&project, 1, 1.0, Preview::Quarter);
    viewer.request(wanted.clone());
    let before = next(&viewer);
    assert!(before.warnings.iter().any(|w| w.contains("peinture")), "{:?}", before.warnings);
    assert_eq!(pixel(&before, 10, 10), [255, 0, 0, 255], "effet inconnu : le clip tel quel");

    // Même demande, même registre : rien n'est refait.
    viewer.request(wanted.clone());
    assert!(viewer.wait(Duration::from_millis(300)).is_none());

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-visionneuse-effets");
    let folder = dir.join("peinture");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("effect.json"), r#"{ "label": "Peinture", "params": [] }"#).unwrap();
    std::fs::write(
        folder.join("shader.wgsl"),
        "@compute @workgroup_size(8, 8)\nfn main(@builtin(global_invocation_id) id: vec3<u32>) {\n    \
         if (!inside(id)) { return; }\n    textureStore(dst, vec2<i32>(id.xy), vec4<f32>(0.0, 0.0, 1.0, 1.0));\n}\n",
    )
    .unwrap();
    let (registry, problems) = EffectRegistry::load(&[&dir]);
    assert!(problems.is_empty(), "{problems:?}");
    effects.replace(registry);

    viewer.request(wanted);
    let after = next(&viewer);
    assert_eq!(pixel(&after, 10, 10), [0, 0, 255, 255]);
}
