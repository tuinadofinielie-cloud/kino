//! La fenêtre « Générer un média » (étape 7.9) : une API locale rend une image, importée dans le projet.

mod common;

use common::gpu;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_ai::{Ai, AiConfig, HttpProvider, MemoryStore};
use kino_app::i18n::Lang;
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn serve_once(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/images", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).unwrap();
            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap();
            }
            if h.trim_end().is_empty() {
                break;
            }
        }
        let mut got = vec![0; len];
        reader.read_exact(&mut got).unwrap();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
    });
    url
}

#[test]
fn une_image_demandee_est_generee_puis_importee() {
    let dir = common::scratch("generation");
    let png = dir.join("rouge.png");
    let ok = Process::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=red:s=64x48", "-frames:v", "1"])
        .arg(&png)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok);
    let mut config = AiConfig::default();
    config.http.push(HttpProvider {
        name: "local".into(),
        label: Some("API locale".into()),
        capabilities: vec!["generate_image".into()],
        url: serve_once(std::fs::read(&png).unwrap()),
        key_header: None,
        key_prefix: String::new(),
        extra: Default::default(),
    });
    let ai = Ai::new(config, Arc::new(MemoryStore::default()));

    let project_file = dir.join("projet.kino");
    let (session, snapshot) = Session::new(Project::new("Génération"), Some(project_file), Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test").with_ai(
        ai,
        None,
        Vec::new(),
    );
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    harness.state_mut().generate_window_mut().open = true;
    settle(&mut harness);
    // La voix n'a pas de fournisseur : l'explication.
    harness.get_by_label("Voix").click();
    settle(&mut harness);
    harness.get_by_label(
        "Génération de voix : aucun fournisseur configuré (fenêtre Intelligence artificielle, menu Affichage)",
    );
    harness.get_by_label("Image").click();
    settle(&mut harness);
    harness.get_by_label("Demande").click();
    settle(&mut harness);
    harness.get_by_label("Demande").type_text("un carré rouge");
    settle(&mut harness);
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
    harness.snapshot_options("generation", &common::snapshot_options());

    harness.get_by_label("Générer").click();
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.state().snapshot().project.media.is_empty() {
        assert!(Instant::now() < deadline, "{:?}", harness.state().generate_window().message());
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    let p = harness.state().snapshot().project.clone();
    let m = &p.media[0];
    assert_eq!((m.kind, m.width, m.height), (MediaKind::Image, Some(64), Some(48)));
    assert_eq!(std::path::Path::new(&m.path), dir.join("genere").join("image-1.png"));
}
