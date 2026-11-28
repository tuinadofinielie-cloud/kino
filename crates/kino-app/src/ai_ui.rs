//! La fenêtre « Intelligence artificielle » (menu Affichage) : l'état de chaque fonction (prête, ou grisée avec
//! l'explication), les chemins de whisper.cpp, et les clés des API.
//!
//! Les réglages vont dans `%APPDATA%\Kino\ai.json` ; les clés, dans le trousseau du système. Une clé saisie n'est
//! jamais réaffichée : la fenêtre dit seulement s'il y en a une.

use crate::i18n::{self, Lang};
use crate::theme;
use eframe::egui::{self, RichText};
use kino_ai::{Ai, Capability};
use std::path::PathBuf;

pub struct AiWindow {
    pub open: bool,
    ai: Ai,
    /// Où écrire les réglages (aucun : rien n'est écrit, comme dans les tests sans réglages).
    path: Option<PathBuf>,
    program: String,
    model: String,
    language: String,
    /// La clé en cours de saisie, par fournisseur HTTP. Vidée dès qu'elle est enregistrée.
    keys: std::collections::BTreeMap<String, String>,
    message: Option<String>,
}

fn text_of(path: &Option<PathBuf>) -> String {
    path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
}

fn path_of(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

impl AiWindow {
    pub fn new(ai: Ai, path: Option<PathBuf>, problems: Vec<String>) -> AiWindow {
        let whisper = ai.config().whisper.clone();
        AiWindow {
            open: false,
            program: text_of(&whisper.program),
            model: text_of(&whisper.model),
            language: whisper.language.unwrap_or_default(),
            ai,
            path,
            keys: Default::default(),
            message: (!problems.is_empty()).then(|| problems.join(" ; ")),
        }
    }

    pub fn ai(&self) -> &Ai {
        &self.ai
    }

    fn save(&mut self, lang: Lang) {
        let mut config = self.ai.config().clone();
        config.whisper.program = path_of(&self.program);
        config.whisper.model = path_of(&self.model);
        let language = self.language.trim();
        config.whisper.language = (!language.is_empty()).then(|| language.to_owned());
        self.ai.set_config(config);
        self.message = match &self.path {
            Some(path) => match self.ai.config().save(path) {
                Ok(()) => Some(i18n::text(lang, "ai.saved").to_owned()),
                Err(e) => Some(e),
            },
            None => None,
        };
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang) {
        if !self.open {
            return;
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        egui::Window::new(t("ai.title"))
            .id(egui::Id::unique("fenetre-ia"))
            .open(&mut open)
            .default_size([560.0, 660.0])
            .collapsible(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| self.contents(ui, lang));
            });
        self.open = open;
    }

    fn contents(&mut self, ui: &mut egui::Ui, lang: Lang) {
        let t = |key| i18n::text(lang, key);
        ui.heading(t("ai.functions"));
        egui::Grid::new("ia-fonctions").num_columns(2).spacing([12.0, 6.0]).striped(true).show(ui, |ui| {
            for capability in Capability::ALL {
                ui.label(t(capability_key(capability)));
                match (self.ai.pick(capability), self.ai.why_not(capability)) {
                    (Ok(p), _) => {
                        ui.label(RichText::new(format!("{} {}", t("ai.ready"), p.label())).color(theme::ACCENT))
                    }
                    (Err(_), Some(why)) | (Err(why), None) => {
                        ui.add(egui::Label::new(RichText::new(why).weak()).wrap())
                    }
                };
                ui.end_row();
            }
        });

        ui.add_space(10.0);
        ui.heading(t("ai.whisper"));
        ui.label(RichText::new(t("ai.whisper_help")).weak());
        egui::Grid::new("ia-whisper").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            for (key, value, hint) in [
                ("ai.program", &mut self.program, "whisper-cli"),
                ("ai.model", &mut self.model, "ggml-base.bin"),
                ("ai.language", &mut self.language, "fr"),
            ] {
                let label = ui.label(t(key));
                ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(320.0)).labelled_by(label.id);
                ui.end_row();
            }
        });
        if ui.button(t("ai.save")).clicked() {
            self.save(lang);
        }

        ui.add_space(10.0);
        ui.heading(t("ai.apis"));
        let apis: Vec<(String, String, String)> =
            self.ai.config().http.iter().map(|h| (h.name.clone(), h.label().to_owned(), h.url.clone())).collect();
        if apis.is_empty() {
            ui.label(RichText::new(t("ai.no_api")).weak());
        }
        for (name, label, url) in apis {
            ui.horizontal(|ui| {
                ui.strong(&label);
                ui.label(RichText::new(url).weak());
            });
            ui.horizontal(|ui| {
                let has = self.ai.has_key(&name);
                ui.label(if has { t("ai.key_saved") } else { t("ai.key_missing") });
                let typed = self.keys.entry(name.clone()).or_default();
                let field = ui.label(t("ai.key_hint"));
                ui.add(egui::TextEdit::singleline(typed).password(true).desired_width(200.0)).labelled_by(field.id);
                if ui.add_enabled(!typed.trim().is_empty(), egui::Button::new(t("ai.key_save"))).clicked() {
                    let key = std::mem::take(typed);
                    self.message = Some(match self.ai.set_key(&name, key.trim()) {
                        Ok(()) => format!("{label} : {}", t("ai.key_done")),
                        Err(e) => e,
                    });
                }
                if has && ui.button(t("ai.key_remove")).clicked() {
                    if let Err(e) = self.ai.remove_key(&name) {
                        self.message = Some(e);
                    }
                }
            });
        }
        ui.label(RichText::new(format!("{} {}", t("ai.keys_where"), self.ai.secrets().describe())).weak());
        if let Some(path) = &self.path {
            ui.label(RichText::new(format!("{} {}", t("ai.file"), path.display())).weak());
        }
        if let Some(message) = &self.message {
            ui.add_space(6.0);
            ui.label(message);
        }
    }
}

fn capability_key(capability: Capability) -> &'static str {
    match capability {
        Capability::Transcribe => "ai.cap.transcribe",
        Capability::Segment => "ai.cap.segment",
        Capability::GenerateImage => "ai.cap.generate_image",
        Capability::GenerateVoice => "ai.cap.generate_voice",
        Capability::GenerateMusic => "ai.cap.generate_music",
        Capability::GenerateVideo => "ai.cap.generate_video",
    }
}
