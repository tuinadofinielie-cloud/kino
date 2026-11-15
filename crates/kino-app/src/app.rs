//! La fenêtre principale : menus, panneaux, barre d'état.
//!
//! L'interface lit l'instantané du projet que la session lui envoie et ne
//! modifie jamais le projet elle-même : chaque action devient une requête.

use crate::i18n::{self, Lang};
use crate::inspector::InspectorPanel;
use crate::library_ui::LibraryPanel;
use crate::theme;
use crate::timeline_ui::TimelinePanel;
use crate::viewer_ui::ViewerPanel;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use kino_core::Project;
use kino_render::Gpu;
use kino_session::{Event, Request, Session, Snapshot};
use std::path::PathBuf;
use std::sync::Arc;

pub struct KinoApp {
    session: Session,
    snapshot: Snapshot,
    lang: Lang,
    /// Nom de la carte graphique, pour la barre d'état.
    gpu: String,
    viewer: ViewerPanel,
    library: LibraryPanel,
    timeline: TimelinePanel,
    inspector: InspectorPanel,
    /// Dernier refus ou échec, affiché dans la barre d'état jusqu'au suivant.
    message: Option<String>,
    /// Fermeture demandée alors que le projet est modifié : on demande quoi faire.
    asking_to_quit: bool,
    /// Enregistrement lancé depuis la question de fermeture : fermer quand il est fait.
    quit_after_save: bool,
    /// Fermeture acceptée : ne plus l'intercepter.
    closing: bool,
    title: String,
}

impl KinoApp {
    /// `render_state` : celui d'eframe quand l'interface dessine sur la carte
    /// `gpu` (les images de la visionneuse s'affichent alors sans copie).
    pub fn new(
        session: Session,
        snapshot: Snapshot,
        gpu: Arc<Gpu>,
        render_state: Option<egui_wgpu::RenderState>,
        lang: Lang,
    ) -> KinoApp {
        let (effects, problems) = kino_render::EffectRegistry::builtin();
        for problem in problems {
            tracing::error!("effet intégré refusé : {problem}");
        }
        let effects = Arc::new(effects);
        KinoApp {
            session,
            snapshot,
            lang,
            gpu: gpu.adapter().to_owned(),
            viewer: ViewerPanel::new(gpu, Arc::clone(&effects), render_state),
            inspector: InspectorPanel::new(effects),
            library: LibraryPanel::new(None),
            timeline: TimelinePanel::default(),
            message: None,
            asking_to_quit: false,
            quit_after_save: false,
            closing: false,
            title: String::new(),
        }
    }

    fn t<'a>(&self, key: &'a str) -> &'a str {
        i18n::text(self.lang, key)
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn inspector(&self) -> &crate::inspector::InspectorPanel {
        &self.inspector
    }

    pub fn viewer(&self) -> &ViewerPanel {
        &self.viewer
    }

    pub fn viewer_mut(&mut self) -> &mut ViewerPanel {
        &mut self.viewer
    }

    /// Le dernier refus ou échec affiché dans la barre d'état.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn timeline(&self) -> &TimelinePanel {
        &self.timeline
    }

    pub fn timeline_mut(&mut self) -> &mut TimelinePanel {
        &mut self.timeline
    }

    pub fn library(&self) -> &LibraryPanel {
        &self.library
    }

    pub fn library_mut(&mut self) -> &mut LibraryPanel {
        &mut self.library
    }

    /// Range les vignettes dans `dir` (rien sur le disque sans cela).
    pub fn with_thumb_cache(self, dir: PathBuf) -> KinoApp {
        self.library.set_cache(Some(dir));
        self
    }

    /// Remplace le nom de la carte dans la barre d'état (images de référence
    /// identiques d'une machine à l'autre).
    pub fn with_gpu_label(mut self, label: &str) -> KinoApp {
        self.gpu = label.to_owned();
        self
    }

    /// Envoie des commandes à la session (tout ou rien, un seul undo) ; le
    /// nouvel instantané arrive à une image suivante.
    pub fn apply(&mut self, commands: Vec<kino_core::Command>) -> u64 {
        self.session.apply(commands)
    }

    /// Une image de l'interface.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.receive(ui.ctx());
        self.shortcuts(ui.ctx());
        self.handle_close(ui.ctx());
        self.viewer.shortcuts(ui.ctx(), &self.snapshot);
        self.viewer.update(ui.ctx(), &self.snapshot);
        for commands in self.library.update(ui.ctx(), &self.snapshot) {
            self.session.apply(commands);
        }

        egui::Panel::top("menus").show(ui, |ui| self.menus(ui));
        egui::Panel::bottom("etat").show(ui, |ui| self.status(ui));
        egui::Panel::bottom("timeline").resizable(true).default_size(290.0).size_range(120.0..=600.0).show(ui, |ui| {
            let before = self.viewer.playhead;
            let out = self.timeline.show(ui, self.lang, &self.snapshot, &self.library, &mut self.viewer.playhead);
            for commands in out.batches {
                self.session.apply(commands);
            }
            if out.message.is_some() {
                self.message = out.message;
            }
            if self.viewer.playhead != before {
                // La visionneuse demande l'image à la prochaine image de l'interface.
                ui.ctx().request_repaint();
            }
        });
        egui::Panel::left("bibliotheque")
            .resizable(true)
            .default_size(240.0)
            .size_range(160.0..=480.0)
            .show(ui, |ui| self.library.show(ui, self.lang, &self.snapshot));
        egui::Panel::right("inspecteur").resizable(true).default_size(280.0).size_range(200.0..=520.0).show(ui, |ui| {
            let selection = self.timeline.selection().clone();
            let out = self.inspector.show(ui, self.lang, &self.snapshot, &selection, &mut self.viewer.playhead);
            for commands in out.batches {
                self.session.apply(commands);
            }
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::VIEWER_BACKGROUND))
            .show(ui, |ui| self.viewer.show(ui, self.lang, &self.snapshot));

        if self.asking_to_quit {
            self.quit_dialog(ui.ctx());
        }
    }

    /// Lit les réponses de la session.
    fn receive(&mut self, ctx: &egui::Context) {
        for event in self.session.poll() {
            match event {
                Event::Changed(snapshot) => self.snapshot = snapshot,
                Event::Applied { .. } => self.message = None,
                Event::Refused { message, .. } => {
                    tracing::info!("refusé : {message}");
                    self.message = Some(message);
                }
                Event::Saved { path } => {
                    tracing::info!("enregistré : {}", path.display());
                    self.message = None;
                    if self.quit_after_save {
                        self.closing = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                Event::SaveFailed { message } => {
                    tracing::warn!("{message}");
                    self.quit_after_save = false;
                    self.message = Some(message);
                }
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)));
        // Ctrl+Maj+Z avant Ctrl+Z : le second accepte aussi Maj enfoncée.
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
            self.session.send(Request::Redo);
        }
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.session.send(Request::Undo);
        }
        if pressed(Modifiers::COMMAND, Key::S) {
            self.save();
        }
    }

    fn save(&mut self) {
        if self.snapshot.path.is_some() {
            self.session.send(Request::Save);
        } else {
            self.message = Some(self.t("status.no_path").to_owned());
        }
    }

    /// Fermer un projet modifié demande confirmation.
    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.snapshot.dirty {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking_to_quit = true;
        }
        let title = format!(
            "{}{} — Kino",
            if self.snapshot.dirty { "• " } else { "" },
            project_title(&self.snapshot.project, self.snapshot.path.as_deref(), self.t("status.untitled"))
        );
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn quit_dialog(&mut self, ctx: &egui::Context) {
        let response = egui::Modal::new(egui::Id::unique("quitter")).show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.heading(self.t("quit.title"));
            ui.label(self.t("quit.body"));
            if self.snapshot.path.is_none() {
                ui.label(egui::RichText::new(self.t("status.no_path")).weak());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_save = self.snapshot.path.is_some();
                if ui.add_enabled(can_save, egui::Button::new(self.t("quit.save"))).clicked() {
                    self.quit_after_save = true;
                    self.asking_to_quit = false;
                    self.session.send(Request::Save);
                }
                if ui.button(self.t("quit.discard")).clicked() {
                    tracing::info!("fermeture sans enregistrer");
                    self.closing = true;
                    self.asking_to_quit = false;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                if ui.button(self.t("quit.cancel")).clicked() {
                    self.asking_to_quit = false;
                }
            });
        });
        if response.should_close() {
            self.asking_to_quit = false;
        }
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(self.t("menu.file"), |ui| {
                if ui.button(self.t("action.save")).clicked() {
                    self.save();
                }
                ui.separator();
                if ui.button(self.t("action.quit")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button(self.t("menu.edit"), |ui| {
                if ui.add_enabled(self.snapshot.can_undo, egui::Button::new(self.t("action.undo"))).clicked() {
                    self.session.send(Request::Undo);
                }
                if ui.add_enabled(self.snapshot.can_redo, egui::Button::new(self.t("action.redo"))).clicked() {
                    self.session.send(Request::Redo);
                }
            });
            ui.menu_button(self.t("menu.view"), |ui| {
                if ui.button(self.t("action.lang")).clicked() {
                    self.lang = if self.lang == Lang::Fr { Lang::En } else { Lang::Fr };
                }
            });
        });
    }

    fn status(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let s = &self.snapshot;
            let name = project_title(&s.project, s.path.as_deref(), self.t("status.untitled"));
            // Un projet neuf, jamais modifié, n'est ni « modifié » ni « enregistré ».
            let state = match (s.dirty, &s.path) {
                (true, _) => format!(" · {}", self.t("status.modified")),
                (false, Some(_)) => format!(" · {}", self.t("status.saved")),
                (false, None) => String::new(),
            };
            ui.label(format!("{name}{state} · {} {}", self.t("status.revision"), s.revision));
            if let Some(message) = &self.message {
                ui.separator();
                ui.colored_label(theme::ACCENT, message);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(&self.gpu).weak());
            });
        });
    }
}

/// Nom affiché : le fichier s'il existe, sinon le nom du projet.
fn project_title(project: &Project, path: Option<&std::path::Path>, untitled: &str) -> String {
    match path.and_then(|p| p.file_stem()) {
        Some(stem) => stem.to_string_lossy().into_owned(),
        None if project.name.is_empty() => untitled.to_owned(),
        None => project.name.clone(),
    }
}

impl eframe::App for KinoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
