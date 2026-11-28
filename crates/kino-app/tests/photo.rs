//! « Fichier → Nouvelle image… » (étape 8.1) : un document photo remplace le projet.

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..6 {
        harness.step();
    }
}

#[test]
fn une_image_carree_remplace_le_projet_vide() {
    let (session, snapshot) = Session::new(Project::new(""), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().new_photo_window_mut().open = true;
    settle(&mut harness);
    harness.get_by_label("Carré 1080").click();
    settle(&mut harness);
    harness.get_by_label("Créer").click();
    settle(&mut harness);
    let p = harness.state().snapshot().project.clone();
    let main = p.main();
    assert!(main.still);
    assert_eq!((main.settings.width, main.settings.height), (1080, 1080));
    assert_eq!(main.tracks[0].name, "Fond");
}
