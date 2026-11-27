//! L'éditeur de courbes : chaque geste (glisser une clé, tirer une poignée,
//! choisir une transition, ajouter ou retirer une clé) devient une seule
//! commande, annulée d'un seul Ctrl+Z.

mod common;

use common::gpu;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::time::{Duration, Instant};

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Une couleur unie de 0 à 2 s, son opacité animée de 0 (0 s) à 1 (1 s) si `animated`.
fn project_with(animated: bool) -> (Project, Id) {
    let mut ed = Editor::new(Project::new("Courbes"));
    let v1 =
        ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) }).unwrap()[0];
    let a = ed
        .apply(Command::AddClip {
            track_id: v1,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: secs(0.0),
            source_in: None,
            duration: Some(secs(2.0)),
            audio_track_id: None,
        })
        .unwrap()[0];
    let keys = vec![
        Keyframe { time: secs(0.0), value: Value::Number(0.0), interp: Interp::Linear },
        Keyframe { time: secs(1.0), value: Value::Number(1.0), interp: Interp::Linear },
    ];
    if animated {
        ed.apply(Command::SetClipAnimation { clip_id: a, prop: "opacity".into(), keys }).unwrap();
    }
    (ed.project().clone(), a)
}

fn project() -> (Project, Id) {
    project_with(true)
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

fn keys(harness: &Harness<'_, KinoApp>, id: Id) -> Vec<Keyframe> {
    match harness.state().snapshot().project.clip(id).unwrap().props.get("opacity") {
        Some(Param::Animated(keys)) => keys.clone(),
        other => panic!("opacité non animée : {other:?}"),
    }
}

fn center(harness: &Harness<'_, KinoApp>, label: &str) -> egui::Pos2 {
    harness.get_by_label(label).rect().center()
}

fn button(harness: &mut Harness<'_, KinoApp>, at: egui::Pos2, pressed: bool) {
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
}

/// Glisse la souris de `from` à `to` en quelques pas, bouton enfoncé.
fn drag(harness: &mut Harness<'_, KinoApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.hover_at(from);
    settle(harness);
    button(harness, from, true);
    settle(harness);
    for i in 1..=4 {
        harness.hover_at(from + (to - from) * (i as f32 / 4.0));
        settle(harness);
    }
    button(harness, to, false);
    settle(harness);
}

fn click(harness: &mut Harness<'_, KinoApp>, at: egui::Pos2) {
    harness.hover_at(at);
    settle(harness);
    button(harness, at, true);
    button(harness, at, false);
    settle(harness);
}

/// Fait le geste, attend la commande, vérifie qu'un seul Ctrl+Z la défait.
fn one_undo(harness: &mut Harness<'_, KinoApp>, id: Id, what: &str, gesture: impl FnOnce(&mut Harness<'_, KinoApp>)) {
    let before = (revision(harness), keys(harness, id));
    gesture(harness);
    until(harness, what, |app| app.snapshot().revision > before.0);
    assert_eq!(revision(harness), before.0 + 1, "{what} : une seule commande");
    let after = keys(harness, id);
    assert_ne!(after, before.1, "{what} : rien n'a changé");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    until(harness, "annulé", |app| app.snapshot().revision > before.0 + 1);
    assert_eq!(keys(harness, id), before.1, "{what} : un Ctrl+Z ramène tout");
    harness.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    until(harness, "rétabli", |app| app.snapshot().revision > before.0 + 2);
    settle(harness);
}

#[test]
fn every_gesture_on_the_curves_is_one_undo() {
    let (project, a) = project();
    let mut harness = harness(project);
    harness.state_mut().timeline_mut().set_selection([a]);
    harness.state_mut().curves_window_mut().open = true;
    settle(&mut harness);
    let prop = harness.get_by_role_and_label(Role::ComboBox, "Propriété");
    assert_eq!(prop.value().as_deref(), Some("Opacité"), "la propriété animée est montrée");
    let fps = harness.state().snapshot().project.main().settings.fps;

    // Glisser la seconde clé vers la gauche et vers le bas : plus tôt, plus bas, sur une image.
    one_undo(&mut harness, a, "clé glissée", |h| {
        let from = center(h, "Clé 2");
        let first = center(h, "Clé 1");
        drag(h, from, from + egui::vec2((first.x - from.x) * 0.4, (first.y - from.y) * 0.3));
    });
    let moved = keys(&harness, a);
    assert!(moved[1].time < secs(1.0) && moved[1].time > secs(0.0), "{:?}", moved[1].time);
    assert_eq!(fps.snap(moved[1].time), moved[1].time, "alignée sur les images");
    assert!(matches!(moved[1].value, Value::Number(v) if v < 1.0 && v > 0.0), "{:?}", moved[1].value);

    // Choisir la première clé montre ses poignées ; en tirer une donne une courbe libre.
    let first = center(&harness, "Clé 1");
    click(&mut harness, first);
    assert!(harness.query_by_label("Poignée 1").is_some(), "les poignées de la clé choisie");
    harness.snapshot_options("courbes", &common::snapshot_options());
    one_undo(&mut harness, a, "poignée tirée", |h| {
        let from = center(h, "Poignée 1");
        drag(h, from, from + egui::vec2(15.0, -40.0));
    });
    assert!(matches!(keys(&harness, a)[0].interp, Interp::Bezier(_)), "{:?}", keys(&harness, a)[0].interp);

    // La transition dans la liste.
    one_undo(&mut harness, a, "transition choisie", |h| {
        h.get_by_role_and_label(Role::ComboBox, "Transition").click();
        settle(h);
        h.get_by_label("Ralentit").click();
        settle(h);
    });
    assert_eq!(keys(&harness, a)[0].interp, Interp::EaseOut);

    // Un double-clic sur le fond ajoute une clé sur la courbe, entre les deux.
    one_undo(&mut harness, a, "clé ajoutée", |h| {
        let (k1, k2) = (center(h, "Clé 1"), center(h, "Clé 2"));
        let at = egui::pos2((k1.x + k2.x) / 2.0, (k1.y + k2.y) / 2.0 - 30.0);
        h.hover_at(at);
        settle(h);
        // Les deux clics dans la même image : le harnais avance de 0,25 s par image, plus que le délai du double-clic.
        for pressed in [true, false, true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
        settle(h);
    });
    let added = keys(&harness, a);
    assert_eq!(added.len(), 3);
    let before_add = Param::Animated(vec![added[0].clone(), added[2].clone()]);
    assert_eq!(added[1].value, before_add.sample(added[1].time), "posée sur la courbe : rien ne saute");

    // Retirer la clé choisie (la nouvelle l'est).
    one_undo(&mut harness, a, "clé retirée", |h| {
        h.get_by_label("Retirer la clé").click();
        settle(h);
    });
    assert_eq!(keys(&harness, a), vec![added[0].clone(), added[2].clone()], "la clé ajoutée est repartie");
}

#[test]
fn the_window_says_what_to_do_without_a_clip_or_animation() {
    let (project, a) = project_with(false);
    let mut harness = harness(project);
    harness.state_mut().curves_window_mut().open = true;
    settle(&mut harness);
    assert!(harness.query_by_label_contains("Choisissez un clip").is_some());
    // Le clip sans animation : la fenêtre dit comment en poser une.
    harness.state_mut().timeline_mut().set_selection([a]);
    settle(&mut harness);
    assert!(harness.query_by_label_contains("Rien d'animé").is_some());
}
