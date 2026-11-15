//! Icônes dessinées (aucune police n'est nécessaire, elles restent nettes à
//! toutes les tailles).

use eframe::egui::{self, epaint::PathShape, pos2, vec2, Pos2, Rect, Response, Sense, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Aller au début : barre puis triangle vers la gauche.
    Start,
    /// Image précédente.
    Previous,
    /// Image suivante.
    Next,
    /// Aller à la fin.
    End,
    /// Lecture : triangle vers la droite.
    Play,
    /// Pause : deux barres.
    Pause,
    /// Image clé : losange, plein quand une clé est posée à la tête de lecture.
    Key { set: bool },
}

/// Un bouton carré portant une icône, avec une bulle d'aide (qui sert aussi
/// de nom pour l'accessibilité et les tests).
pub fn button(ui: &mut egui::Ui, icon: Icon, label: &str) -> Response {
    sized(ui, icon, label, vec2(26.0, 22.0), vec2(8.0, 6.0))
}

/// Le même en petit, pour une ligne de l'inspecteur.
pub fn small(ui: &mut egui::Ui, icon: Icon, label: &str) -> Response {
    sized(ui, icon, label, vec2(18.0, 18.0), vec2(5.0, 5.0))
}

fn sized(ui: &mut egui::Ui, icon: Icon, label: &str, size: egui::Vec2, margin: egui::Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        ui.painter().rect(
            rect,
            visuals.corner_radius,
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        paint(ui.painter(), rect.shrink2(margin), icon, visuals.fg_stroke.color);
    }
    response.on_hover_text(label)
}

fn paint(painter: &egui::Painter, r: Rect, icon: Icon, color: egui::Color32) {
    let triangle = |tip: Pos2, base_x: f32| {
        PathShape::convex_polygon(vec![tip, pos2(base_x, r.top()), pos2(base_x, r.bottom())], color, Stroke::NONE)
    };
    let bar = |x: f32| Rect::from_min_max(pos2(x, r.top()), pos2(x + 2.0, r.bottom()));
    let mid = r.center().y;
    match icon {
        Icon::Start => {
            painter.rect_filled(bar(r.left()), 0.0, color);
            painter.add(triangle(pos2(r.left() + 2.0, mid), r.right()));
        }
        Icon::Previous => {
            painter.add(triangle(pos2(r.left(), mid), r.right()));
        }
        Icon::Next => {
            painter.add(triangle(pos2(r.right(), mid), r.left()));
        }
        Icon::End => {
            painter.add(triangle(pos2(r.right() - 2.0, mid), r.left()));
            painter.rect_filled(bar(r.right() - 2.0), 0.0, color);
        }
        // En couleur d'accent : à ne pas confondre avec « image suivante ».
        Icon::Play => {
            let accent = crate::theme::ACCENT;
            let points = vec![pos2(r.right(), mid), pos2(r.left(), r.top()), pos2(r.left(), r.bottom())];
            painter.add(PathShape::convex_polygon(points, accent, Stroke::NONE));
        }
        Icon::Pause => {
            let color = crate::theme::ACCENT;
            let w = (r.width() / 3.0).max(2.0);
            painter.rect_filled(Rect::from_min_max(r.min, pos2(r.left() + w, r.bottom())), 0.0, color);
            painter.rect_filled(Rect::from_min_max(pos2(r.right() - w, r.top()), r.max), 0.0, color);
        }
        Icon::Key { set } => {
            let c = r.center();
            let h = r.height().min(r.width()) / 2.0;
            let points = vec![pos2(c.x, c.y - h), pos2(c.x + h, c.y), pos2(c.x, c.y + h), pos2(c.x - h, c.y)];
            let fill = if set { crate::theme::ACCENT } else { egui::Color32::TRANSPARENT };
            let stroke = Stroke::new(1.2, if set { crate::theme::ACCENT } else { color });
            painter.add(PathShape::convex_polygon(points, fill, stroke));
        }
    }
}
