//! Fenêtre « Générer un média » (Fichier → Générer un média…) : une image, une voix, une musique ou une vidéo
//! demandée en texte à l'API des réglages de l'IA (dans un fil). Le fichier est rangé dans `genere/` à côté du
//! projet, puis importé comme un fichier déposé sur la fenêtre. C'est le même calcul que l'outil MCP
//! `generate_media`.

use crate::i18n::{self, Lang};
use eframe::egui::{self, RichText};
use kino_ai::{Ai, Capability};
use kino_session::Snapshot;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

const KINDS: [(Capability, &str); 4] = [
    (Capability::GenerateImage, "generate.image"),
    (Capability::GenerateVoice, "generate.voice"),
    (Capability::GenerateMusic, "generate.music"),
    (Capability::GenerateVideo, "generate.video"),
];

pub struct GenerateWindow {
    pub open: bool,
    capability: Capability,
    prompt: String,
    job: Option<Receiver<Result<PathBuf, String>>>,
    message: Option<String>,
}

impl Default for GenerateWindow {
    fn default() -> GenerateWindow {
        GenerateWindow {
            open: false,
            capability: Capability::GenerateImage,
            prompt: String::new(),
            job: None,
            message: None,
        }
    }
}

/// `genere/` à côté du projet ; le dossier temporaire si le projet n'est pas enregistré.
pub fn generated_dir(snapshot: &Snapshot) -> PathBuf {
    match snapshot.path.as_ref().and_then(|p| p.parent()) {
        Some(dir) => dir.join("genere"),
        None => std::env::temp_dir().join("kino-genere"),
    }
}

impl GenerateWindow {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    fn start(&mut self, ai: Ai, dir: PathBuf) {
        let (capability, prompt) = (self.capability, self.prompt.trim().to_owned());
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("kino-generation".into()).spawn(move || {
            let result = ai.generator(capability).and_then(|p| {
                p.generator().ok_or("ce fournisseur ne génère pas".to_string())?.generate(capability, &prompt, &dir)
            });
            let _ = tx.send(result);
        });
        match spawned {
            Ok(_) => {
                self.message = None;
                self.job = Some(rx);
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    fn poll(&mut self, lang: Lang) -> Option<PathBuf> {
        let rx = self.job.as_ref()?;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("le fil de la génération s'est arrêté".into()),
        };
        self.job = None;
        match result {
            Ok(path) => {
                self.message = Some(format!("{} {}", i18n::text(lang, "generate.done"), path.display()));
                Some(path)
            }
            Err(e) => {
                self.message = Some(e);
                None
            }
        }
    }

    /// Une image de la fenêtre ; le fichier généré, à importer, quand il arrive.
    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, snapshot: &Snapshot, ai: &Ai) -> Option<PathBuf> {
        let out = self.poll(lang);
        if !self.open {
            return out;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        egui::Window::new(t("generate.title"))
            .id(egui::Id::unique("fenetre-generation"))
            .open(&mut open)
            .default_width(420.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (cap, key) in KINDS {
                        ui.selectable_value(&mut self.capability, cap, t(key));
                    }
                });
                let label = ui.label(t("generate.prompt"));
                ui.add(egui::TextEdit::multiline(&mut self.prompt).desired_rows(3).desired_width(f32::INFINITY))
                    .labelled_by(label.id);
                match (&self.job, ai.generator(self.capability)) {
                    (Some(_), _) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t("generate.running"));
                        });
                    }
                    (None, Err(why)) => {
                        ui.add(egui::Label::new(RichText::new(why).weak()).wrap());
                    }
                    (None, Ok(p)) => {
                        ui.label(RichText::new(format!("{} {}", t("generate.with"), p.label())).weak());
                        let ready = !self.prompt.trim().is_empty();
                        if ui.add_enabled(ready, egui::Button::new(t("generate.run"))).clicked() {
                            self.start(ai.clone(), generated_dir(snapshot));
                        }
                    }
                }
                ui.label(RichText::new(t("generate.cost")).weak());
                if let Some(m) = &self.message {
                    ui.label(m);
                }
            });
        self.open = open;
        out
    }
}
