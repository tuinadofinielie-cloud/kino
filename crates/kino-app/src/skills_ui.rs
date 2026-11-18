//! La fenêtre « Skills » : les guides `.md` que lisent les agents, ceux du
//! projet (dossier `skills` à côté du fichier) et ceux de l'utilisateur
//! (`%APPDATA%\Kino\skills`). On les lit, on les modifie, on en crée depuis
//! un modèle. Mêmes fichiers et même règle que le serveur MCP
//! (`kino_agent::skills`) : à nom égal, le projet gagne.
//!
//! Les dossiers ne sont relus qu'à l'ouverture, après une création ou un
//! enregistrement, et sur « Actualiser » : rien sur le disque à chaque image.

use crate::i18n::{self, Lang};
use eframe::egui::{self, RichText};
use kino_agent::skills::{self, Dir, Origin, Skill};
use std::path::{Path, PathBuf};

/// Le skill ouvert dans l'éditeur.
pub struct Editing {
    pub name: String,
    pub path: PathBuf,
    pub origin: Origin,
    pub text: String,
    /// Le texte du fichier, pour savoir s'il y a des changements.
    saved: String,
}

impl Editing {
    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }
}

#[derive(Default)]
pub struct SkillsWindow {
    pub open: bool,
    dirs: Vec<Dir>,
    list: Vec<Skill>,
    pub editing: Option<Editing>,
    /// Le nom tapé pour un nouveau skill.
    pub new_name: String,
    /// Où le créer : dans le projet (sinon pour tous les projets).
    pub new_in_project: bool,
    /// Dernière erreur (création, lecture, écriture).
    pub message: Option<String>,
}

impl SkillsWindow {
    /// Ouvre la fenêtre et relit les dossiers.
    pub fn open_with(&mut self, project_file: Option<&Path>, global: Option<&Path>) {
        self.open = true;
        self.message = None;
        self.new_in_project = project_file.is_some();
        self.refresh(project_file, global);
    }

    /// Relit les dossiers (le projet ouvert a pu changer, ou les fichiers).
    pub fn refresh(&mut self, project_file: Option<&Path>, global: Option<&Path>) {
        self.dirs = skills::dirs(project_file, global);
        self.list = skills::list(&self.dirs);
        if !self.dirs.iter().any(|d| d.origin == Origin::Project) {
            self.new_in_project = false;
        }
    }

    pub fn list(&self) -> &[Skill] {
        &self.list
    }

    fn dir(&self, origin: Origin) -> Option<&Dir> {
        self.dirs.iter().find(|d| d.origin == origin)
    }

    /// Ouvre `name` dans l'éditeur. Refusé tant que l'ouvert a des changements.
    pub fn select(&mut self, name: &str) -> bool {
        if self.editing.as_ref().is_some_and(Editing::dirty) {
            return false;
        }
        let Some(skill) = self.list.iter().find(|s| s.name == name) else { return false };
        match std::fs::read_to_string(&skill.path) {
            Ok(text) => {
                self.editing = Some(Editing {
                    name: skill.name.clone(),
                    path: skill.path.clone(),
                    origin: skill.origin,
                    saved: text.clone(),
                    text,
                });
                self.message = None;
                true
            }
            Err(e) => {
                self.message = Some(format!("{} : {e}", skill.path.display()));
                false
            }
        }
    }

    /// Écrit le texte de l'éditeur dans son fichier.
    pub fn save(&mut self) -> Result<(), String> {
        let Some(editing) = &mut self.editing else { return Ok(()) };
        std::fs::write(&editing.path, &editing.text).map_err(|e| format!("{} : {e}", editing.path.display()))?;
        editing.saved = editing.text.clone();
        tracing::info!("skill enregistré : {}", editing.path.display());
        self.list = skills::list(&self.dirs);
        Ok(())
    }

    /// Oublie les changements de l'éditeur.
    pub fn revert(&mut self) {
        if let Some(editing) = &mut self.editing {
            editing.text = editing.saved.clone();
        }
    }

    /// Crée `new_name` depuis le modèle, dans le projet ou le dossier global, et l'ouvre.
    pub fn create(&mut self) -> Result<PathBuf, String> {
        if self.editing.as_ref().is_some_and(Editing::dirty) {
            return Err("enregistrer ou abandonner d'abord les changements du skill ouvert".into());
        }
        let origin = if self.new_in_project { Origin::Project } else { Origin::Global };
        let dir = self.dir(origin).ok_or("aucun dossier pour ce skill")?.path.clone();
        let name = self.new_name.trim().to_owned();
        let path = skills::create(&dir, &name)?;
        tracing::info!("skill créé : {}", path.display());
        self.list = skills::list(&self.dirs);
        self.new_name.clear();
        self.editing = None;
        // Un skill global du même nom qu'un skill du projet est créé mais caché : on ouvre quand même le nouveau.
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        self.editing = Some(Editing { name, path: path.clone(), origin, saved: text.clone(), text });
        Ok(path)
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, project_file: Option<&Path>, global: Option<&Path>) {
        if !self.open {
            return;
        }
        let t = |key| i18n::text(lang, key);
        let origin_label = |origin: Origin| match origin {
            Origin::Project => t("skills.project"),
            Origin::Global => t("skills.global"),
        };
        let mut open = self.open;
        let mut chosen = None;
        let (mut save, mut revert, mut create, mut refresh) = (false, false, false, false);
        egui::Window::new(t("skills.title"))
            .id(egui::Id::unique("fenetre-skills"))
            .open(&mut open)
            .default_size([760.0, 520.0])
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(RichText::new(t("skills.hint")).weak());
                ui.separator();
                let dirty = self.editing.as_ref().is_some_and(Editing::dirty);
                // Le bas d'abord : création et messages restent visibles quelle que soit la hauteur.
                egui::Panel::bottom("skills-bas").show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(t("skills.new"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_name)
                                .hint_text(t("skills.new_hint"))
                                .desired_width(180.0),
                        );
                        let has_project = self.dir(Origin::Project).is_some();
                        ui.add_enabled_ui(has_project, |ui| {
                            ui.radio_value(&mut self.new_in_project, true, t("skills.project"))
                                .on_disabled_hover_text(t("skills.unsaved_project"));
                        });
                        ui.radio_value(&mut self.new_in_project, false, t("skills.global"));
                        let valid = skills::valid_name(self.new_name.trim());
                        if ui.add_enabled(valid && !dirty, egui::Button::new(t("skills.create"))).clicked() {
                            create = true;
                        }
                        if ui.button(t("skills.refresh")).clicked() {
                            refresh = true;
                        }
                    });
                    if let Some(message) = &self.message {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    }
                });
                egui::Panel::left("skills-liste").resizable(true).default_size(220.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if self.list.is_empty() {
                            ui.label(RichText::new(t("skills.none")).weak());
                        }
                        for skill in &self.list {
                            let selected = self.editing.as_ref().is_some_and(|e| e.path == skill.path);
                            let mut job = egui::text::LayoutJob::default();
                            job.append(&skill.name, 0.0, egui::TextFormat::default());
                            let weak = egui::TextFormat { color: ui.visuals().weak_text_color(), ..Default::default() };
                            job.append(&format!("  {}", origin_label(skill.origin)), 0.0, weak);
                            let row = ui.add_enabled(
                                selected || !dirty,
                                egui::Button::selectable(selected, job).frame_when_inactive(false),
                            );
                            let mut tip = skill.summary.clone();
                            if skill.shadows {
                                tip.push_str("\n\n");
                                tip.push_str(t("skills.shadows"));
                            }
                            let row = row.on_hover_text(tip).on_disabled_hover_text(t("skills.save_first"));
                            if row.clicked() && !selected {
                                chosen = Some(skill.name.clone());
                            }
                        }
                    });
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    let Some(editing) = &mut self.editing else {
                        ui.label(RichText::new(t("skills.pick")).weak());
                        return;
                    };
                    ui.horizontal(|ui| {
                        ui.strong(&editing.name);
                        ui.label(RichText::new(origin_label(editing.origin)).weak());
                        if editing.dirty() {
                            ui.label(RichText::new("•").strong());
                        }
                    });
                    // Le dossier et le fichier ; le chemin complet en bulle (il dépend de la machine).
                    let short: PathBuf =
                        editing.path.iter().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect();
                    ui.label(RichText::new(short.display().to_string()).monospace().weak().small())
                        .on_hover_text(editing.path.display().to_string());
                    ui.horizontal(|ui| {
                        let dirty = editing.dirty();
                        if ui.add_enabled(dirty, egui::Button::new(t("skills.save"))).clicked() {
                            save = true;
                        }
                        if ui.add_enabled(dirty, egui::Button::new(t("skills.revert"))).clicked() {
                            revert = true;
                        }
                        if ui.button(t("skills.reveal")).clicked() {
                            reveal(&editing.path);
                        }
                    });
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut editing.text)
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .desired_rows(20),
                        );
                    });
                });
            });
        self.open = open;
        if let Some(name) = chosen {
            self.select(&name);
        }
        if save {
            if let Err(e) = self.save() {
                self.message = Some(e);
            }
        }
        if revert {
            self.revert();
        }
        if create {
            self.message = self.create().err();
        }
        if refresh {
            self.refresh(project_file, global);
        }
    }
}

/// Montre le fichier dans l'Explorateur.
fn reveal(path: &Path) {
    let launched = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    if let Err(e) = launched {
        tracing::warn!("explorateur : {e}");
    }
}
