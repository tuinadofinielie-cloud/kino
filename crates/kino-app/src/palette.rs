//! La palette de commandes (Ctrl+K) : on tape quelques lettres du nom d'une
//! action, Entrée la lance. Flèches pour choisir, Échap pour fermer.

use crate::actions::{self, Action, Keymap};
use crate::i18n::{self, Lang};
use eframe::egui::{self, Key, Modifiers};

#[derive(Default)]
pub struct Palette {
    open: bool,
    query: String,
    /// Rang de la ligne choisie dans les résultats.
    chosen: usize,
    /// Le champ prend la main à l'ouverture.
    focus: bool,
}

impl Palette {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Ouvre une palette vide (ou la ferme si elle l'était déjà).
    pub fn toggle(&mut self) {
        if self.open {
            self.open = false;
        } else {
            *self = Palette { open: true, focus: true, ..Palette::default() };
        }
    }

    /// Les résultats de la recherche en cours.
    pub fn results(&self, lang: Lang) -> Vec<Action> {
        // La palette ne se propose pas elle-même.
        actions::search(&self.query, lang).into_iter().filter(|&a| a != Action::Palette).collect()
    }

    /// Une image de la palette ; renvoie l'action à lancer. `enabled` dit si
    /// une action a un sens maintenant (une action grisée ne se lance pas).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        keymap: &Keymap,
        enabled: impl Fn(Action) -> bool,
    ) -> Option<Action> {
        if !self.open {
            return None;
        }
        let t = |key| i18n::text(lang, key);
        let results = self.results(lang);
        // Les flèches et Entrée sont pour la liste, pas pour le champ.
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if !results.is_empty() {
            if down {
                self.chosen = (self.chosen + 1) % results.len();
            }
            if up {
                self.chosen = (self.chosen + results.len() - 1) % results.len();
            }
        }
        self.chosen = self.chosen.min(results.len().saturating_sub(1));
        let mut run = enter.then(|| results.get(self.chosen).copied()).flatten();

        let id = egui::Id::unique("palette");
        let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, [0.0, 72.0]);
        let response = egui::Modal::new(id).area(area).show(ctx, |ui| {
            ui.set_width(460.0);
            let label = ui.label(egui::RichText::new(t("palette.title")).strong());
            let before = self.query.clone();
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query).hint_text(t("palette.hint")).desired_width(f32::INFINITY),
            );
            let field = field.labelled_by(label.id);
            if self.focus {
                field.request_focus();
                self.focus = false;
            }
            if self.query != before {
                self.chosen = 0;
            }
            ui.add_space(4.0);
            let results = self.results(lang);
            if results.is_empty() {
                ui.label(egui::RichText::new(t("palette.none")).weak());
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (rank, &action) in results.iter().enumerate() {
                    let on = enabled(action);
                    let name = action.label(lang);
                    let mut button = egui::Button::selectable(rank == self.chosen, name).frame_when_inactive(false);
                    if let Some(keys) = keymap.text(action, lang) {
                        button = button.shortcut_text(keys);
                    }
                    let row = ui.add_enabled(on, button.min_size(egui::vec2(ui.available_width(), 0.0)));
                    if rank == self.chosen && (up || down) {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        run = Some(action);
                    }
                }
            });
        });
        if response.should_close() {
            self.open = false;
        }
        let run = run.filter(|&a| enabled(a));
        if run.is_some() {
            self.open = false;
        }
        run
    }
}
