//! Thème sombre : l'image montée doit rester ce qu'il y a de plus lumineux à l'écran.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme, Visuals};

/// Couleur d'accent (sélection, tête de lecture).
pub const ACCENT: Color32 = Color32::from_rgb(232, 146, 58);
/// Média manquant, erreur.
pub const MISSING: Color32 = Color32::from_rgb(226, 84, 76);
/// Fond de la visionneuse, autour de l'image.
pub const VIEWER_BACKGROUND: Color32 = Color32::from_rgb(12, 12, 13);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(Theme::Dark);
    let mut visuals = Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(30, 31, 34);
    visuals.window_fill = Color32::from_rgb(36, 37, 41);
    visuals.extreme_bg_color = Color32::from_rgb(20, 20, 22);
    visuals.faint_bg_color = Color32::from_rgb(38, 39, 43);
    visuals.selection.bg_fill = ACCENT.linear_multiply(0.45);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.window_corner_radius = CornerRadius::same(6);
    ctx.set_visuals_of(Theme::Dark, visuals);
    ctx.style_mut_of(Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
    });
}
