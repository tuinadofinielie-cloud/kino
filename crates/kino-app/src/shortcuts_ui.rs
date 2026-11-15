//! La fenêtre « Raccourcis clavier » : chaque action, ses raccourcis, et de
//! quoi les changer. « Modifier » attend la prochaine combinaison de touches ;
//! Échap annule. Un raccourci déjà pris est retiré de l'autre action, et un
//! message le dit.

use crate::actions::{self, Action, Keymap};
use crate::i18n::{self, Lang};
use crate::theme;
use eframe::egui::{self, Event, KeyboardShortcut};

#[derive(Default)]
pub struct ShortcutsWindow {
    pub open: bool,
    /// L'action qui attend sa nouvelle combinaison.
    capturing: Option<Action>,
    /// Dernier changement, en clair (raccourci retiré d'une autre action…).
    note: Option<String>,
}

impl ShortcutsWindow {
    pub fn capturing(&self) -> Option<Action> {
        self.capturing
    }

    /// Commence l'attente d'une combinaison pour `action` (aussi pour les tests).
    pub fn capture(&mut self, action: Action) {
        self.open = true;
        self.capturing = Some(action);
        self.note = None;
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Lit la combinaison attendue avant que quoi que ce soit d'autre ne voie
    /// les touches. Renvoie vrai si la table a changé (à enregistrer).
    pub fn take_keys(&mut self, ctx: &egui::Context, keymap: &mut Keymap, lang: Lang) -> bool {
        let Some(action) = self.capturing else { return false };
        let pressed = ctx.input_mut(|i| {
            let found = i.events.iter().find_map(|e| match e {
                Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            });
            // Rien d'autre ne doit réagir à cette touche.
            if found.is_some() {
                i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)));
            }
            found
        });
        let Some((key, modifiers)) = pressed else { return false };
        self.capturing = None;
        if key == egui::Key::Escape && modifiers.is_none() {
            return false;
        }
        let shortcut = KeyboardShortcut::new(modifiers, key);
        self.note = keymap.bind(action, shortcut).map(|other| {
            i18n::text(lang, "shortcuts.moved")
                .replace("{key}", &actions::display(&shortcut, lang))
                .replace("{action}", other.label(lang))
        });
        true
    }

    /// Une image de la fenêtre ; renvoie vrai si la table a changé.
    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, keymap: &mut Keymap) -> bool {
        if !self.open {
            return false;
        }
        let t = |key| i18n::text(lang, key);
        let mut changed = false;
        let mut open = self.open;
        egui::Window::new(t("shortcuts.title"))
            .id(egui::Id::unique("raccourcis"))
            .open(&mut open)
            .default_size([560.0, 480.0])
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(ctx.content_rect().center_top() + egui::vec2(0.0, 60.0))
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(t("shortcuts.help")).weak());
                if let Some(note) = &self.note {
                    ui.colored_label(theme::ACCENT, note);
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("raccourcis_grille").num_columns(3).striped(true).spacing([12.0, 6.0]).show(
                        ui,
                        |ui| {
                            for &action in Action::ALL {
                                let name = ui.label(action.label(lang));
                                let keys = if self.capturing == Some(action) {
                                    egui::RichText::new(t("shortcuts.waiting")).color(theme::ACCENT)
                                } else {
                                    let text = keymap.all_text(action, lang);
                                    if text.is_empty() {
                                        egui::RichText::new(t("shortcuts.none")).weak()
                                    } else {
                                        egui::RichText::new(text).monospace()
                                    }
                                };
                                ui.label(keys);
                                ui.horizontal(|ui| {
                                    if ui.button(t("shortcuts.change")).labelled_by(name.id).clicked() {
                                        self.capture(action);
                                    }
                                    let has = !keymap.shortcuts(action).is_empty();
                                    if ui
                                        .add_enabled(has, egui::Button::new(t("shortcuts.clear")))
                                        .labelled_by(name.id)
                                        .clicked()
                                    {
                                        keymap.clear(action);
                                        self.note = None;
                                        changed = true;
                                    }
                                    let default = keymap.shortcuts(action) == Keymap::default().shortcuts(action);
                                    if ui
                                        .add_enabled(!default, egui::Button::new(t("shortcuts.reset")))
                                        .labelled_by(name.id)
                                        .clicked()
                                    {
                                        let taken = keymap.reset(action);
                                        self.note = (!taken.is_empty()).then(|| {
                                            let names: Vec<_> = taken.iter().map(|a| a.label(lang)).collect();
                                            format!("{} {}", t("shortcuts.kept_by"), names.join(", "))
                                        });
                                        changed = true;
                                    }
                                });
                                ui.end_row();
                            }
                        },
                    );
                });
            });
        if !open {
            self.open = false;
            self.capturing = None;
        }
        changed
    }
}
