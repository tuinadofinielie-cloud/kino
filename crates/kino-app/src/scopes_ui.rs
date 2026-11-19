//! Fenêtre des oscilloscopes (Affichage → Oscilloscopes…) : la forme d'onde
//! et le vecteurscope de l'image affichée par la visionneuse, recalculés sur
//! la carte à chaque nouvelle image tant que la fenêtre est ouverte. Les
//! repères (pourcentages, cibles des couleurs à 75 %) sont dessinés ici.

use crate::i18n::{self, Lang};
use crate::viewer::Shown;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use kino_render::Gpu;

#[derive(Default)]
pub struct ScopesWindow {
    pub open: bool,
    texture: Option<egui::TextureHandle>,
    /// Le numéro de l'image dont on a les oscilloscopes.
    done: Option<u64>,
    failure: Option<String>,
}

/// Les cibles du vecteurscope : nom et couleur à 75 % (valeurs sRGB).
const TARGETS: [(&str, [f32; 3]); 6] = [
    ("R", [0.75, 0.0, 0.0]),
    ("Mg", [0.75, 0.0, 0.75]),
    ("B", [0.0, 0.0, 0.75]),
    ("Cy", [0.0, 0.75, 0.75]),
    ("G", [0.0, 0.75, 0.0]),
    ("Yl", [0.75, 0.75, 0.0]),
];

/// Place d'une couleur sRGB dans le vecteurscope, de 0 à 1 (même calcul que
/// le shader : Cb vers la droite, Cr vers le haut, BT.709, échelle 0,9).
pub fn vector_position(rgb: [f32; 3]) -> (f32, f32) {
    let y = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    let cb = (rgb[2] - y) / 1.8556;
    let cr = (rgb[0] - y) / 1.5748;
    (0.5 + 0.9 * cb, 0.5 - 0.9 * cr)
}

impl ScopesWindow {
    /// Vrai quand les oscilloscopes d'une image sont prêts à l'écran.
    pub fn ready(&self) -> bool {
        self.texture.is_some() && self.failure.is_none()
    }

    /// `shown` : l'image de la visionneuse et son numéro (qui change à chaque image).
    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, gpu: &Gpu, shown: Option<(&Shown, u64)>) {
        if !self.open {
            return;
        }
        let t = |key| i18n::text(lang, key);
        if let Some((shown, serial)) = shown {
            if self.done != Some(serial) {
                self.done = Some(serial);
                match kino_render::scopes(gpu, &shown.image) {
                    Ok(frame) => {
                        let size = [frame.width as usize, frame.height as usize];
                        let image = egui::ColorImage::from_rgba_unmultiplied(size, &frame.pixels);
                        match &mut self.texture {
                            Some(handle) => handle.set(image, egui::TextureOptions::LINEAR),
                            None => {
                                self.texture =
                                    Some(ctx.load_texture("oscilloscopes", image, egui::TextureOptions::LINEAR))
                            }
                        }
                        self.failure = None;
                    }
                    Err(e) => self.failure = Some(e.to_string()),
                }
            }
        }
        let mut open = self.open;
        egui::Window::new(t("scopes.title")).open(&mut open).default_size([560.0, 330.0]).resizable(true).show(
            ctx,
            |ui| {
                if let Some(message) = &self.failure {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                }
                let Some(texture) = &self.texture else {
                    ui.label(egui::RichText::new(t("scopes.waiting")).weak());
                    return;
                };
                let side = ((ui.available_width() - 16.0) / 2.0).clamp(120.0, ui.available_height().max(120.0) - 24.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(t("scopes.waveform"));
                        let rect = scope_image(ui, texture, side, 0.0, 8.0);
                        waveform_marks(ui, rect);
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(t("scopes.vectorscope"));
                        let rect = scope_image(ui, texture, side, 0.5, 0.0);
                        vector_marks(ui, rect);
                    });
                });
            },
        );
        self.open = open;
        if !self.open {
            // Fermée : plus rien à garder ni à recalculer.
            self.texture = None;
            self.done = None;
        }
    }
}

/// Une moitié de l'image des oscilloscopes (`u0` : 0 à gauche, 0,5 à droite)
/// sur un fond noir carré, avec `margin` points de noir en haut et en bas (le
/// 0 et le 100 % de la forme d'onde ne collent pas au bord). Rend la place de l'image.
fn scope_image(ui: &mut egui::Ui, texture: &egui::TextureHandle, side: f32, u0: f32, margin: f32) -> Rect {
    let (frame, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
    let rect = frame.shrink2(Vec2::new(0.0, margin));
    let uv = Rect::from_min_max(Pos2::new(u0, 0.0), Pos2::new(u0 + 0.5, 1.0));
    ui.painter().rect_filled(frame, 0.0, Color32::BLACK);
    ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
    rect
}

fn mark_color() -> Color32 {
    Color32::from_rgba_unmultiplied(200, 200, 200, 70)
}

/// Les lignes à 0, 25, 50, 75 et 100 % de la forme d'onde.
fn waveform_marks(ui: &egui::Ui, rect: Rect) {
    let painter = ui.painter_at(rect.expand(1.0));
    for percent in [0, 25, 50, 75, 100] {
        let y = rect.bottom() - rect.height() * percent as f32 / 100.0;
        painter.hline(rect.x_range(), y, Stroke::new(1.0, mark_color()));
        let at = Pos2::new(rect.left() + 3.0, (y - 2.0).max(rect.top() + 9.0));
        painter.text(at, egui::Align2::LEFT_BOTTOM, percent.to_string(), egui::FontId::monospace(9.0), mark_color());
    }
}

/// Le centre, le cercle de saturation 75 % et les cibles des couleurs.
fn vector_marks(ui: &egui::Ui, rect: Rect) {
    let painter = ui.painter_at(rect.expand(1.0));
    let at = |(u, v): (f32, f32)| Pos2::new(rect.left() + u * rect.width(), rect.top() + v * rect.height());
    let center = rect.center();
    let stroke = Stroke::new(1.0, mark_color());
    painter.line_segment([center - Vec2::X * 6.0, center + Vec2::X * 6.0], stroke);
    painter.line_segment([center - Vec2::Y * 6.0, center + Vec2::Y * 6.0], stroke);
    let red = at(vector_position(TARGETS[0].1));
    painter.circle_stroke(center, (red - center).length(), stroke);
    for (name, rgb) in TARGETS {
        let p = at(vector_position(rgb));
        let c = Color32::from_rgb((rgb[0] * 255.0) as u8, (rgb[1] * 255.0) as u8, (rgb[2] * 255.0) as u8);
        painter.rect_stroke(
            Rect::from_center_size(p, Vec2::splat(8.0)),
            0.0,
            Stroke::new(1.0, c),
            egui::StrokeKind::Middle,
        );
        let away = (p - center).normalized() * 11.0;
        painter.text(p + away, egui::Align2::CENTER_CENTER, name, egui::FontId::monospace(9.0), c);
    }
}
