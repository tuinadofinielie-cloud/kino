//! Fenêtre « Nouvelle image » (Fichier → Nouvelle image…) : la taille d'un document photo, avec des formats
//! courants ; « Créer » remplace le projet (après la question habituelle s'il a changé).

use crate::i18n::{self, Lang};
use eframe::egui;

/// Formats proposés : clé du nom, largeur, hauteur.
const PRESETS: [(&str, u32, u32); 5] = [
    ("photo.hd", 1920, 1080),
    ("photo.square", 1080, 1080),
    ("photo.story", 1080, 1920),
    ("photo.a4", 2480, 3508),
    ("photo.print", 6000, 4000),
];

pub struct NewPhotoWindow {
    pub open: bool,
    width: u32,
    height: u32,
}

impl Default for NewPhotoWindow {
    fn default() -> NewPhotoWindow {
        NewPhotoWindow { open: false, width: 1920, height: 1080 }
    }
}

impl NewPhotoWindow {
    /// Une image de la fenêtre ; la taille choisie quand on clique « Créer ».
    pub fn show(&mut self, ctx: &egui::Context, lang: Lang) -> Option<(u32, u32)> {
        if !self.open {
            return None;
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        let mut out = None;
        egui::Window::new(t("photo.title"))
            .id(egui::Id::unique("fenetre-nouvelle-image"))
            .open(&mut open)
            .default_width(320.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (key, w, h) in PRESETS {
                        if ui.selectable_label((self.width, self.height) == (w, h), t(key)).clicked() {
                            (self.width, self.height) = (w, h);
                        }
                    }
                });
                egui::Grid::new("nouvelle-image").num_columns(2).show(ui, |ui| {
                    for (key, value) in [("photo.width", &mut self.width), ("photo.height", &mut self.height)] {
                        let label = ui.label(t(key));
                        ui.add(egui::DragValue::new(value).range(1..=16_384).suffix(" px")).labelled_by(label.id);
                        ui.end_row();
                    }
                });
                if ui.button(t("photo.create")).clicked() {
                    out = Some((self.width, self.height));
                }
            });
        self.open = open && out.is_none();
        out
    }
}
