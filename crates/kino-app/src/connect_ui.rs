//! La fenêtre « Brancher un agent » : on choisit l'agent, Kino montre le
//! fichier qu'il écrirait et son contenu complet, et n'écrit qu'après un clic
//! sur « Écrire ».

use crate::connect::{self, Agent, Places, Plan};
use crate::i18n::{self, Lang};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

#[derive(Default)]
pub struct ConnectWindow {
    pub open: bool,
    pub agent: Option<Agent>,
    /// Le plan calculé pour l'agent choisi (refait à chaque ouverture et changement).
    plan: Option<Result<Plan, String>>,
    /// Résultat de la dernière écriture.
    pub done: Option<Result<PathBuf, String>>,
}

impl ConnectWindow {
    /// Ouvre la fenêtre pour `agent` (celui du programme choisi dans le terminal, sinon Claude Code).
    pub fn open_for(&mut self, agent: Option<Agent>, places: &Places) {
        self.open = true;
        self.agent = Some(agent.unwrap_or(Agent::ClaudeCode));
        self.done = None;
        self.refresh(places);
    }

    pub fn refresh(&mut self, places: &Places) {
        self.plan = self.agent.map(|a| connect::plan(a, places));
    }

    pub fn plan(&self) -> Option<&Result<Plan, String>> {
        self.plan.as_ref()
    }

    /// Écrit le fichier du plan (comme le bouton « Écrire »).
    pub fn write(&mut self, places: &Places) {
        let Some(Ok(plan)) = &self.plan else { return };
        self.done = Some(connect::apply(plan).map(|_| plan.path.clone()));
        if let Some(Ok(path)) = &self.done {
            tracing::info!("configuration MCP écrite : {}", path.display());
        }
        self.refresh(places);
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, places: &Places) {
        if !self.open {
            return;
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        let mut write = false;
        let mut changed = false;
        egui::Window::new(t("connect.title"))
            .id(egui::Id::unique("fenetre-brancher"))
            .open(&mut open)
            .default_size([620.0, 460.0])
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(RichText::new(t("connect.hint")).weak());
                ui.horizontal(|ui| {
                    for agent in Agent::ALL {
                        if ui.selectable_label(self.agent == Some(agent), agent.name()).clicked() {
                            self.agent = Some(agent);
                            self.done = None;
                            changed = true;
                        }
                    }
                });
                ui.separator();
                match &self.plan {
                    None => {}
                    Some(Err(e)) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                    Some(Ok(plan)) => {
                        ui.horizontal(|ui| {
                            ui.label(t("connect.file"));
                            ui.monospace(plan.path.display().to_string());
                        });
                        let state = if plan.unchanged {
                            t("connect.unchanged")
                        } else if plan.existed {
                            t("connect.merge")
                        } else {
                            t("connect.new")
                        };
                        ui.label(RichText::new(state).weak());
                        for warning in &plan.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, warning);
                        }
                        egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&plan.content).monospace().size(12.0))
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!plan.unchanged, egui::Button::new(t("connect.write"))).clicked() {
                                write = true;
                            }
                            match &self.done {
                                Some(Ok(_)) => {
                                    ui.label(t("connect.written"));
                                }
                                Some(Err(e)) => {
                                    ui.colored_label(ui.visuals().error_fg_color, e);
                                }
                                None => {}
                            }
                        });
                    }
                }
            });
        self.open = open;
        if changed {
            self.refresh(places);
        }
        if write {
            self.write(places);
        }
    }
}
