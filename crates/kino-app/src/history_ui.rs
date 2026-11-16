//! La fenêtre « Historique » : chaque étape avec son auteur (vous, ou le nom
//! de l'agent) et ses commandes. Un clic sur une étape y ramène le projet
//! (annuler ou rétablir d'un coup) ; les étapes annulées restent visibles,
//! grisées, tant qu'on ne fait pas un nouveau geste.

use crate::i18n::{self, Lang};
use crate::theme;
use eframe::egui::{self, Color32, RichText};
use kino_core::{Step, USER};
use kino_session::Snapshot;

/// Couleur des étapes faites par un agent : on les distingue d'un coup d'œil.
pub const AGENT: Color32 = Color32::from_rgb(120, 170, 235);

#[derive(Default)]
pub struct HistoryWindow {
    pub open: bool,
}

/// Le nom affiché d'une commande (`add_clip` → « Ajouter un clip ») ; le nom brut s'il n'est pas traduit.
pub fn command_label(lang: Lang, name: &str) -> String {
    let key = format!("cmd.{name}");
    let text = i18n::text(lang, &key);
    if text == key {
        name.to_owned()
    } else {
        text.to_owned()
    }
}

/// « Ajouter un clip ×3, Déplacer un clip ».
pub fn step_label(lang: Lang, step: &Step) -> String {
    let mut parts: Vec<(&str, usize)> = Vec::new();
    for name in &step.commands {
        match parts.last_mut() {
            Some((last, n)) if last == name => *n += 1,
            _ => parts.push((name, 1)),
        }
    }
    let parts: Vec<String> = parts
        .into_iter()
        .map(|(name, n)| {
            let label = command_label(lang, name);
            if n > 1 {
                format!("{label} ×{n}")
            } else {
                label
            }
        })
        .collect();
    parts.join(", ")
}

/// « Vous » pour l'utilisateur, sinon le nom de l'agent.
pub fn author_label(lang: Lang, author: &str) -> String {
    if author == USER {
        i18n::text(lang, "history.you").to_owned()
    } else {
        author.to_owned()
    }
}

impl HistoryWindow {
    /// Une image de la fenêtre ; renvoie le nombre d'étapes à avoir faites si
    /// on a cliqué sur une étape.
    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, snapshot: &Snapshot) -> Option<usize> {
        if !self.open {
            return None;
        }
        let t = |key| i18n::text(lang, key);
        let history = &snapshot.history;
        let mut chosen = None;
        let mut open = self.open;
        egui::Window::new(t("history.title"))
            .id(egui::Id::unique("fenetre-historique"))
            .open(&mut open)
            .default_size([420.0, 420.0])
            .pivot(egui::Align2::RIGHT_TOP)
            .default_pos(ctx.content_rect().right_top() + egui::vec2(-300.0, 60.0))
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(RichText::new(t("history.hint")).weak());
                ui.separator();
                egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                    let current = history.done.len();
                    let row = |ui: &mut egui::Ui, index: usize, author: Option<&str>, text: String| {
                        let done = index <= current;
                        let mut job = egui::text::LayoutJob::default();
                        let format = |color: Color32| egui::TextFormat {
                            color: if done { color } else { ui.visuals().weak_text_color() },
                            ..Default::default()
                        };
                        if let Some(author) = author {
                            let color = if author == USER { ui.visuals().text_color() } else { AGENT };
                            job.append(&author_label(lang, author), 0.0, format(color));
                            job.append(" · ", 0.0, format(ui.visuals().weak_text_color()));
                        }
                        job.append(&text, 0.0, format(ui.visuals().text_color()));
                        let selected = index == current;
                        let response = ui.add(egui::Button::selectable(selected, job).frame_when_inactive(false));
                        if selected {
                            ui.painter().rect_filled(
                                egui::Rect::from_min_size(
                                    response.rect.left_top(),
                                    egui::vec2(3.0, response.rect.height()),
                                ),
                                1.0,
                                theme::ACCENT,
                            );
                        }
                        response.clicked()
                    };
                    if row(ui, 0, None, t("history.start").to_owned()) {
                        chosen = Some(0);
                    }
                    let steps = history.done.iter().chain(history.undone.iter());
                    for (i, step) in steps.enumerate() {
                        if row(ui, i + 1, Some(&step.author), step_label(lang, step)) {
                            chosen = Some(i + 1);
                        }
                    }
                });
            });
        self.open = open;
        chosen.filter(|&n| n != history.done.len())
    }
}
