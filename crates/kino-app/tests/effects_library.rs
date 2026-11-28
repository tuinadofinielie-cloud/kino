//! La bibliothèque des effets et transitions, et les préréglages d'effets de
//! l'inspecteur : chaque clic devient un seul lot de commandes.

mod common;

use common::gpu;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::sync::Arc;
use std::time::{Duration, Instant};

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

fn kinds(harness: &Harness<'_, KinoApp>, clip: Id) -> Vec<String> {
    harness.state().snapshot().project.clip(clip).unwrap().effects.iter().map(|e| e.kind.clone()).collect()
}

fn search(harness: &mut Harness<'_, KinoApp>, text: &str) {
    harness.get_by_label("Chercher").click();
    settle(harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.key_press(egui::Key::Backspace);
    if !text.is_empty() {
        harness.get_by_label("Chercher").type_text(text);
    }
    settle(harness);
}

#[test]
fn effects_transitions_and_presets_are_put_on_the_selection() {
    let mut ed = Editor::new(Project::new("Bibliothèque"));
    let v1 = ed.apply(Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: None }).unwrap()[0];
    let solid = |ed: &mut Editor, start: f64| {
        ed.apply(Command::AddClip {
            track_id: v1,
            media_id: None,
            source_sequence_id: None,
            generator: Some(Generator::Solid),
            start: Time::from_secs(start),
            source_in: None,
            duration: Some(Time::from_secs(2.0)),
            audio_track_id: None,
        })
        .unwrap()[0]
    };
    let (a, b) = (solid(&mut ed, 0.0), solid(&mut ed, 2.0));
    let presets = common::scratch("preglages-effets");

    let (session, snapshot) = Session::new(ed.project().clone(), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 1000.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().effects_window_mut().set_presets_dir(presets.clone());
    harness.state_mut().inspector_mut().set_effect_presets_dir(presets.clone());
    harness.state_mut().effects_window_mut().open = true;
    settle(&mut harness);
    harness.get_by_label("Choisissez des clips dans la timeline pour y poser un élément.");
    harness.state_mut().timeline_mut().set_selection([a]);
    settle(&mut harness);

    // Un effet vidéo sur le clip choisi.
    search(&mut harness, "vignette");
    harness.get_by_label("Poser").click();
    until(&mut harness, "effet posé", |app| app.snapshot().revision == 1);
    assert_eq!(kinds(&harness, a), ["vignette"]);

    // Une transition vers le clip suivant.
    search(&mut harness, "fondu encha");
    harness.get_by_label("Poser").click();
    until(&mut harness, "transition posée", |app| app.snapshot().revision == 2);
    let project = harness.state().snapshot().project.clone();
    let transition = &project.main().tracks[0].transitions[0];
    assert_eq!((transition.left, transition.kind.as_str()), (a, "cross_dissolve"));

    // Un effet audio ne va pas sur un clip vidéo : un message, rien ne change.
    search(&mut harness, "compresseur");
    harness.get_by_label("Poser").click();
    settle(&mut harness);
    assert_eq!(harness.state().status_message(), Some("Choisissez d'abord un clip d'une piste audio."));
    assert_eq!(harness.state().snapshot().revision, 2);

    // Enregistrer la pile du clip dans l'inspecteur…
    harness.get_by_label("Enregistrer les effets…").click();
    settle(&mut harness);
    harness.get_by_label("Nom").click();
    settle(&mut harness);
    harness.get_by_label("Nom").type_text("Look sombre");
    settle(&mut harness);
    harness.get_by_label("Enregistrer").click();
    settle(&mut harness);
    assert!(presets.join("look_sombre.json").exists(), "{:?}", harness.state().status_message());

    // … puis la poser sur l'autre clip depuis la bibliothèque.
    harness.state_mut().timeline_mut().set_selection([b]);
    harness.state_mut().effects_window_mut().set_presets_dir(presets.clone());
    settle(&mut harness);
    search(&mut harness, "sombre");
    harness.get_by_label("Poser").click();
    until(&mut harness, "préréglage posé", |app| app.snapshot().revision == 3);
    assert_eq!(kinds(&harness, b), ["vignette"]);

    search(&mut harness, "");
    {
        let deadline = Instant::now() + Duration::from_secs(60);
        // L'image de la visionneuse arrive d'un fil : la capture attend celle du projet tel qu'il est.
        while !harness
            .state()
            .viewer()
            .shown()
            .is_some_and(|s| Arc::ptr_eq(&s.job.project, &harness.state().snapshot().project))
        {
            assert!(Instant::now() < deadline, "image de la visionneuse à jour");
            std::thread::sleep(Duration::from_millis(10));
            harness.step();
        }
    }
    harness.snapshot_options("effets", &common::snapshot_options());
}
