//! La fenêtre « Intelligence artificielle » (étape 7.1) : l'état des fonctions, les réglages de whisper.cpp
//! écrits dans ai.json, les clés dans le trousseau et jamais réaffichées.

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_ai::fake::Fake;
use kino_ai::{Ai, AiConfig, Capability, HttpProvider, MemoryStore, SecretStore};
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::Project;
use kino_session::{Options, Session};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn harness(ai: Ai, path: Option<PathBuf>) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(Project::new("IA"), None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test").with_ai(
        ai,
        path,
        Vec::new(),
    );
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 860.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().ai_window_mut().open = true;
    settle(&mut harness);
    harness
}

fn images_api() -> AiConfig {
    let mut config = AiConfig::default();
    config.http.push(HttpProvider {
        name: "images".into(),
        label: Some("Images (API)".into()),
        capabilities: vec!["generate_image".into()],
        url: "https://api.example.com/v1/images".into(),
        key_header: Some("Authorization".into()),
        key_prefix: "Bearer".into(),
        extra: BTreeMap::new(),
    });
    config
}

#[test]
fn chaque_fonction_est_prete_ou_grisee_avec_son_explication() {
    let ai = Ai::new(images_api(), Arc::new(MemoryStore::default()))
        .with_provider(Arc::new(Fake::ready("Faux transcripteur", &[Capability::Transcribe])));
    let mut harness = harness(ai, None);
    harness.get_by_label("Prête : Faux transcripteur");
    harness.get_by_label(
        "Images (API) : pas de clé : enregistrez-la dans la fenêtre Intelligence artificielle (menu Affichage)",
    );
    harness.get_by_label("Pas de clé");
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
    harness.snapshot_options("ia", &common::snapshot_options());
}

#[test]
fn la_cle_va_au_trousseau_et_les_chemins_dans_ai_json() {
    let dir = common::scratch("ia-reglages");
    let path = dir.join("ai.json");
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let mut harness = harness(Ai::new(images_api(), secrets.clone()), Some(path.clone()));

    harness.get_by_label("Nouvelle clé").click();
    settle(&mut harness);
    harness.get_by_label("Nouvelle clé").type_text("sk-saisie-dans-la-fenetre");
    settle(&mut harness);
    harness.get_by_label("Enregistrer la clé").click();
    settle(&mut harness);
    assert_eq!(secrets.get("ai.images").unwrap().as_deref(), Some("sk-saisie-dans-la-fenetre"));
    harness.get_by_label("Clé enregistrée");
    harness.get_by_label("Prête : Images (API)");
    assert!(harness.query_by_label_contains("sk-saisie").is_none(), "la clé n'est jamais réaffichée");

    harness.get_by_label("Modèle").click();
    settle(&mut harness);
    harness.get_by_label("Modèle").type_text("C:\\modeles\\ggml-base.bin");
    settle(&mut harness);
    harness.get_by_label("Enregistrer les réglages").click();
    settle(&mut harness);
    harness.get_by_label("Réglages de l'IA enregistrés.");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("ggml-base.bin"), "{text}");
    assert!(!text.contains("sk-saisie"), "{text}");
    let (config, problems) = AiConfig::load(&path);
    assert!(problems.is_empty());
    assert_eq!(config.http.len(), 1, "l'API décrite est gardée");

    harness.get_by_label("Retirer la clé").click();
    settle(&mut harness);
    assert_eq!(secrets.get("ai.images").unwrap(), None);
    harness.get_by_label("Pas de clé");
}
