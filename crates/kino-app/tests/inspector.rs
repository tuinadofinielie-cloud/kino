//! L'inspecteur : chaque réglage devient une seule commande une fois le geste
//! fini, les images clés se posent à la tête de lecture, les effets et
//! transitions s'ajoutent et se retirent.

mod common;

use common::gpu;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::{self, Lang, TEXTS};
use kino_app::inspector::{blend_key, choice_key, prop_key};
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::time::{Duration, Instant};

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

fn solid(track_id: Id, start: f64, duration: f64) -> Command {
    Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id: None,
        generator: Some(Generator::Solid),
        start: secs(start),
        source_in: None,
        duration: Some(secs(duration)),
        audio_track_id: None,
    }
}

/// V1 : deux couleurs unies bord à bord (0–2 s et 2–4 s) ; V2 : une à 1–2 s.
fn project() -> (Project, Id, Id, Id) {
    let mut ed = Editor::new(Project::new("Réglages"));
    let v1 =
        ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) }).unwrap()[0];
    let v2 =
        ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V2".into()) }).unwrap()[0];
    let a = ed.apply(solid(v1, 0.0, 2.0)).unwrap()[0];
    let b = ed.apply(solid(v1, 2.0, 2.0)).unwrap()[0];
    let c = ed.apply(solid(v2, 1.0, 1.0)).unwrap()[0];
    (ed.project().clone(), a, b, c)
}

fn harness(project: Project) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 1100.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    settle(&mut harness);
    harness
}

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

fn revision(harness: &Harness<'_, KinoApp>) -> u64 {
    harness.state().snapshot().revision
}

fn clip(harness: &Harness<'_, KinoApp>, id: Id) -> Clip {
    harness.state().snapshot().project.clip(id).unwrap().clone()
}

fn select(harness: &mut Harness<'_, KinoApp>, ids: &[Id]) {
    harness.state_mut().timeline_mut().set_selection(ids.iter().copied());
    settle(harness);
}

fn click_label(harness: &mut Harness<'_, KinoApp>, label: &str) {
    harness.get_all_by_label(label).next().unwrap_or_else(|| panic!("introuvable : {label}")).click();
    settle(harness);
}

#[test]
fn every_property_and_blend_mode_has_a_text() {
    for spec in CLIP_PROPS {
        let key = prop_key(spec.name);
        assert_ne!(key, "prop.unknown", "propriété sans texte : {}", spec.name);
        assert!(TEXTS.iter().any(|(k, _, _)| *k == key), "texte manquant : {key}");
        // Chaque choix d'une liste (fusion, style et alignement d'un texte) a son texte.
        for choice in spec.choices() {
            let key = choice_key(choice);
            assert_ne!(key, "blend.unknown", "choix sans texte : {}", choice);
            assert!(TEXTS.iter().any(|(k, _, _)| *k == key), "texte manquant : {key}");
        }
    }
    for mode in BLEND_MODES {
        let key = blend_key(mode);
        assert!(TEXTS.iter().any(|(k, _, _)| *k == key), "texte manquant : {key}");
    }
    assert_eq!(i18n::text(Lang::En, prop_key("opacity")), "Opacity");
}

#[test]
fn nothing_one_group_or_several() {
    let (project, a, _, c) = project();
    let mut harness = harness(project);
    harness.get_by_label("Rien de sélectionné.");
    select(&mut harness, &[a]);
    harness.get_by_role_and_label(Role::Label, "Opacité");
    harness.get_by_role_and_label(Role::Label, "Couleur");
    harness.get_by_label("Ajouter un effet…");
    // Une couleur unie n'a ni vitesse ni son.
    assert!(harness.query_by_role_and_label(Role::Label, "Vitesse").is_none());
    assert!(harness.query_by_role_and_label(Role::Label, "Volume (dB)").is_none());
    select(&mut harness, &[a, c]);
    harness.get_by_label("2 clips sélectionnés : choisissez-en un pour le régler.");
}

#[test]
fn a_slider_sends_one_command_when_released() {
    let (project, a, _, _) = project();
    let mut harness = harness(project);
    select(&mut harness, &[a]);
    let slider = harness.get_by_role(Role::Slider).rect();
    let (from, to) = (slider.right_center() - egui::vec2(2.0, 0.0), slider.center());
    harness.hover_at(from);
    settle(&mut harness);
    harness.drag_at(from);
    settle(&mut harness);
    for i in 1..=4 {
        harness.hover_at(from + (to - from) * (i as f32 / 4.0));
        settle(&mut harness);
    }
    // Pendant le geste : rien d'envoyé.
    assert!(harness.state().inspector().busy());
    assert_eq!(revision(&harness), 0);
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    settle(&mut harness);
    until(&mut harness, "opacité", |app| app.snapshot().revision == 1);
    assert!(!harness.state().inspector().busy());
    let opacity = clip(&harness, a).prop("opacity", Time::ZERO).unwrap().as_number().unwrap();
    assert!((0.3..0.7).contains(&opacity), "opacité {opacity}");
    // Un seul undo pour tout le geste.
    std::thread::sleep(Duration::from_millis(100));
    settle(&mut harness);
    assert_eq!(revision(&harness), 1);
}

#[test]
fn keyframes_are_set_at_the_playhead_and_can_be_reached() {
    let (project, a, _, _) = project();
    let mut harness = harness(project);
    select(&mut harness, &[a]);
    harness.state_mut().viewer_mut().playhead = secs(1.0);
    settle(&mut harness);
    // La première ligne animable est la position.
    click_label(&mut harness, "Poser une image clé à la tête de lecture");
    until(&mut harness, "clé posée", |app| app.snapshot().revision == 1);
    match clip(&harness, a).props.get("position") {
        Some(Param::Animated(keys)) => assert_eq!(keys.iter().map(|k| k.time).collect::<Vec<_>>(), [secs(1.0)]),
        other => panic!("position non animée : {other:?}"),
    }
    harness.get_by_label("Retirer l'image clé de la tête de lecture");
    // Ailleurs dans le clip, « clé précédente » ramène la tête de lecture dessus.
    harness.state_mut().viewer_mut().playhead = secs(1.5);
    settle(&mut harness);
    click_label(&mut harness, "Image clé précédente");
    assert_eq!(harness.state().viewer().playhead, secs(1.0));
    click_label(&mut harness, "Retirer l'image clé de la tête de lecture");
    until(&mut harness, "clé retirée", |app| app.snapshot().revision == 2);
    assert!(!matches!(clip(&harness, a).props.get("position"), Some(Param::Animated(k)) if !k.is_empty()));
}

#[test]
fn effects_come_with_controls_from_their_manifest() {
    let (project, a, _, _) = project();
    let mut harness = harness(project);
    select(&mut harness, &[a]);
    click_label(&mut harness, "Ajouter un effet…");
    click_label(&mut harness, "Vignette");
    until(&mut harness, "effet ajouté", |app| app.snapshot().revision == 1);
    assert_eq!(clip(&harness, a).effects[0].kind, "vignette");
    // Les réglages du manifeste : trois nombres bornés, donc trois curseurs (plus l'opacité).
    for name in ["amount", "size", "softness"] {
        harness.get_by_role_and_label(Role::Label, name);
    }
    assert_eq!(harness.get_all_by_role(Role::Slider).count(), 4);
    // L'image de la visionneuse, avec l'effet, arrive de son fil (lent en rendu logiciel).
    until(&mut harness, "image avec l'effet", |app| app.viewer().shown().is_some_and(|s| s.job.revision == 1));
    harness.run();
    harness.snapshot_options("inspecteur", &common::snapshot_options().threshold(1.0).max_failed_pixels(600));
    click_label(&mut harness, "Retirer");
    until(&mut harness, "effet retiré", |app| app.snapshot().revision == 2);
    assert!(clip(&harness, a).effects.is_empty());
}

#[test]
fn an_audio_clip_takes_audio_effects() {
    let mut ed = Editor::new(Project::new("Son"));
    let media = ed
        .apply(Command::ImportMedia {
            path: "voix.wav".into(),
            kind: MediaKind::Audio,
            duration: Some(secs(4.0)),
            width: None,
            height: None,
            fps: None,
            has_audio: Some(true),
        })
        .unwrap()[0];
    let track = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: None }).unwrap()[0];
    let a = ed
        .apply(Command::AddClip {
            track_id: track,
            media_id: Some(media),
            source_sequence_id: None,
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(secs(4.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let mut harness = harness(ed.project().clone());
    select(&mut harness, &[a]);
    click_label(&mut harness, "Ajouter un effet…");
    // Les effets audio seulement.
    assert!(harness.query_by_label("Vignette").is_none());
    click_label(&mut harness, "Compresseur");
    until(&mut harness, "effet ajouté", |app| app.snapshot().revision == 1);
    assert_eq!(clip(&harness, a).effects[0].kind, "compressor");
    for name in ["threshold", "ratio", "attack", "release", "makeup"] {
        harness.get_by_role_and_label(Role::Label, name);
    }
}

#[test]
fn a_transition_joins_two_touching_clips() {
    let (project, a, b, c) = project();
    let mut harness = harness(project);
    select(&mut harness, &[c]);
    harness.get_by_label("Aucun clip ne suit celui-ci bord à bord.");
    select(&mut harness, &[a]);
    click_label(&mut harness, "Ajouter une transition…");
    click_label(&mut harness, "Fondu enchaîné");
    until(&mut harness, "transition", |app| app.snapshot().revision == 1);
    let track = |h: &Harness<'_, KinoApp>| h.state().snapshot().project.main().tracks[0].clone();
    let added = track(&harness).transitions[0].clone();
    assert_eq!((added.left, added.right, added.kind.as_str()), (a, b, "cross_dissolve"));
    assert_eq!(added.duration, secs(1.0));
    // Changer le placement la remplace, en un seul undo.
    // Le placement est la plus basse des listes de l'inspecteur (à droite de la fenêtre).
    let inspector = harness.get_by_label("Inspecteur").rect().left() - 20.0;
    let combos = harness.get_all_by_role(Role::ComboBox).filter(|n| n.rect().left() > inspector);
    combos.max_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().click();
    settle(&mut harness);
    click_label(&mut harness, "Commence à la coupe");
    until(&mut harness, "placement", |app| app.snapshot().revision == 2);
    assert_eq!(track(&harness).transitions[0].align, CutAlign::StartAtCut);
    click_label(&mut harness, "Retirer la transition");
    until(&mut harness, "retrait", |app| app.snapshot().revision == 3);
    assert!(track(&harness).transitions.is_empty());
}

fn keys(harness: &Harness<'_, KinoApp>, id: Id, prop: &str) -> Vec<(Time, Value)> {
    match clip(harness, id).props.get(prop) {
        Some(Param::Animated(keys)) => keys.iter().map(|k| (k.time, k.value.clone())).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn a_preset_is_applied_then_the_animation_copied_and_pasted() {
    let (project, a, b, _) = project();
    let mut harness = harness(project);
    select(&mut harness, &[a]);
    // Rien d'animé : rien à copier.
    assert!(harness.state().inspector().copied().is_none());

    let presets = |harness: &mut Harness<'_, KinoApp>| {
        harness.get_by_role_and_label(Role::ComboBox, "Animation").click();
        settle(harness);
    };
    presets(&mut harness);
    let before = revision(&harness);
    click_label(&mut harness, "Fondu entrant");
    until(&mut harness, "préréglage appliqué", |app| app.snapshot().revision > before);
    let faded = keys(&harness, a, "opacity");
    assert_eq!(faded, vec![(Time::ZERO, Value::Number(0.0)), (secs(0.5), Value::Number(1.0))]);
    // Un titre seulement : la machine à écrire n'est pas proposée pour une couleur unie.
    presets(&mut harness);
    assert!(harness.query_by_label("Glisse depuis la gauche").is_some(), "la liste est ouverte");
    assert!(harness.query_by_label("Machine à écrire").is_none());
    presets(&mut harness); // referme la liste

    click_label(&mut harness, "Copier l'animation");
    assert!(harness.state().inspector().copied().is_some_and(|c| c.id == a));
    select(&mut harness, &[b]);
    let before = revision(&harness);
    click_label(&mut harness, "Coller l'animation");
    until(&mut harness, "animation collée", |app| app.snapshot().revision > before);
    assert_eq!(keys(&harness, b, "opacity"), faded);

    // Un seul Ctrl+Z retire le collage, le préréglage du premier clip reste.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    until(&mut harness, "collage annulé", |app| app.snapshot().project.clip(b).unwrap().props.is_empty());
    assert_eq!(keys(&harness, a, "opacity"), faded);
}

#[test]
fn masks_are_added_set_and_removed_from_the_inspector() {
    let (project, a, _, _) = project();
    let mut harness = harness(project);
    select(&mut harness, &[a]);
    let masks = |h: &Harness<'_, KinoApp>| clip(h, a).masks;

    let before = revision(&harness);
    click_label(&mut harness, "Ajouter un masque…");
    click_label(&mut harness, "Ellipse");
    until(&mut harness, "masque ajouté", |app| app.snapshot().revision > before);
    let added = masks(&harness);
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].shape, MaskShape::Ellipse);
    // Une boîte de la moitié de l'image : visible tout de suite.
    assert_eq!(added[0].prop("size", Time::ZERO), Some(Value::Point(Point { x: 960.0, y: 540.0 })));

    let before = revision(&harness);
    harness.get_by_role_and_label(Role::CheckBox, "Inversé").click();
    settle(&mut harness);
    until(&mut harness, "masque inversé", |app| app.snapshot().revision > before);
    assert!(masks(&harness)[0].inverted);

    let before = revision(&harness);
    harness.get_by_role_and_label(Role::ComboBox, "Mode").click();
    settle(&mut harness);
    click_label(&mut harness, "Soustraire");
    until(&mut harness, "mode changé", |app| app.snapshot().revision > before);
    assert_eq!(masks(&harness)[0].mode, MaskMode::Subtract);

    // Le cache se choisit dans la liste des propriétés.
    assert!(harness.query_by_label("Cache").is_some());

    let before = revision(&harness);
    click_label(&mut harness, "Retirer");
    until(&mut harness, "masque retiré", |app| app.snapshot().revision > before);
    assert!(masks(&harness).is_empty());
    // Un Ctrl+Z le ramène tel qu'il était.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    until(&mut harness, "retrait annulé", |app| !app.snapshot().project.clip(a).unwrap().masks.is_empty());
    let back = &masks(&harness)[0];
    assert!(back.inverted && back.mode == MaskMode::Subtract);
}

#[test]
fn a_lut_parameter_offers_a_file_choice() {
    let (project, a, _, _) = project();
    let mut harness = harness(project);
    select(&mut harness, &[a]);
    click_label(&mut harness, "Ajouter un effet…");
    click_label(&mut harness, "Table de couleurs (LUT)");
    until(&mut harness, "effet ajouté", |app| app.snapshot().revision == 1);
    assert_eq!(clip(&harness, a).effects[0].kind, "lut");
    // Le chemin ne se tape pas : le nom du fichier (aucun ici) et « Choisir… ».
    harness.get_by_role_and_label(Role::Label, "file");
    harness.get_by_label("Aucun fichier");
    harness.get_by_role_and_label(Role::Button, "Choisir…");
}
