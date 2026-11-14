//! Le panneau de la visionneuse : tête de lecture, résolution d'aperçu, image
//! rendue par le fil de [`crate::viewer`], avertissements du rendu.

use crate::i18n::{self, Lang};
use crate::icons::{self, Icon};
use crate::theme;
use crate::viewer::{timecode, Job, Outcome, Preview, Shown, Viewer};
use eframe::egui::{self, Color32, Key, Stroke};
use kino_core::Time;
use kino_render::{EffectRegistry, Gpu};
use kino_session::Snapshot;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Où l'image s'affiche : directement depuis la carte (egui dessine sur la
/// même), ou recopiée en mémoire (tests, interface sans carte partagée).
enum Texture {
    Native(egui::TextureId),
    Copied(egui::TextureHandle),
}

pub struct ViewerPanel {
    viewer: Viewer,
    render_state: Option<egui_wgpu::RenderState>,
    /// Le contexte egui, connu à la première image : le fil s'en sert pour
    /// demander un nouvel affichage quand une image est prête.
    repaint: Arc<Mutex<Option<egui::Context>>>,
    pub playhead: Time,
    pub preview: Preview,
    texture: Option<Texture>,
    /// L'image affichée (gardée tant qu'egui l'utilise).
    shown: Option<Shown>,
    failure: Option<String>,
}

impl ViewerPanel {
    /// `render_state` : celui d'eframe quand l'interface dessine sur la carte
    /// de `gpu` ; `None` : les images sont recopiées en mémoire.
    pub fn new(gpu: Arc<Gpu>, render_state: Option<egui_wgpu::RenderState>) -> ViewerPanel {
        let (effects, problems) = EffectRegistry::builtin();
        for problem in problems {
            tracing::error!("effet intégré refusé : {problem}");
        }
        let repaint: Arc<Mutex<Option<egui::Context>>> = Arc::default();
        let notify = {
            let repaint = Arc::clone(&repaint);
            Box::new(move || {
                if let Some(ctx) = repaint.lock().ok().and_then(|c| c.clone()) {
                    ctx.request_repaint();
                }
            })
        };
        let viewer = Viewer::start(gpu, Arc::new(effects), render_state.is_none(), notify);
        ViewerPanel {
            viewer,
            render_state,
            repaint,
            playhead: Time::ZERO,
            preview: Preview::default(),
            texture: None,
            shown: None,
            failure: None,
        }
    }

    /// L'image affichée, s'il y en a une.
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// Attend l'image demandée (tests).
    pub fn wait_for_image(&mut self, ctx: &egui::Context, timeout: Duration) -> bool {
        match self.viewer.wait(timeout) {
            Some(outcome) => {
                self.accept(ctx, outcome);
                true
            }
            None => false,
        }
    }

    /// Demande l'image de la tête de lecture et prend celles qui sont arrivées.
    pub fn update(&mut self, ctx: &egui::Context, snapshot: &Snapshot) {
        if let Ok(mut repaint) = self.repaint.lock() {
            repaint.get_or_insert_with(|| ctx.clone());
        }
        let sequence = snapshot.project.main();
        let end = sequence.duration();
        self.playhead = sequence.settings.fps.snap(self.playhead.clamp(Time::ZERO, end));
        self.viewer.request(Job {
            project: Arc::clone(&snapshot.project),
            revision: snapshot.revision,
            sequence_id: sequence.id,
            at: self.playhead,
            preview: self.preview,
        });
        if let Some(outcome) = self.viewer.poll() {
            self.accept(ctx, outcome);
        }
    }

    fn accept(&mut self, ctx: &egui::Context, outcome: Outcome) {
        let shown = match outcome {
            Outcome::Shown(shown) => shown,
            Outcome::Failed { message, .. } => {
                self.failure = Some(message);
                return;
            }
        };
        self.failure = None;
        match (&self.render_state, &shown.pixels) {
            (Some(state), _) => {
                let view = shown.image.view();
                let mut renderer = state.renderer.write();
                let filter = egui_wgpu::wgpu::FilterMode::Linear;
                match self.texture {
                    Some(Texture::Native(id)) => {
                        renderer.update_egui_texture_from_wgpu_texture(&state.device, &view, filter, id)
                    }
                    _ => {
                        self.texture =
                            Some(Texture::Native(renderer.register_native_texture(&state.device, &view, filter)))
                    }
                }
            }
            (None, Some(pixels)) => {
                let size = [shown.image.width as usize, shown.image.height as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, pixels);
                match &mut self.texture {
                    Some(Texture::Copied(handle)) => handle.set(image, egui::TextureOptions::LINEAR),
                    _ => {
                        let handle = ctx.load_texture("visionneuse", image, egui::TextureOptions::LINEAR);
                        self.texture = Some(Texture::Copied(handle));
                    }
                }
            }
            (None, None) => {}
        }
        self.shown = Some(shown);
    }

    /// Flèches : image par image ; Origine / Fin : début et fin de la séquence.
    pub fn shortcuts(&mut self, ctx: &egui::Context, snapshot: &Snapshot) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let sequence = snapshot.project.main();
        let frame = sequence.settings.fps.frame();
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowLeft) {
                self.playhead = self.playhead - frame;
            }
            if i.key_pressed(Key::ArrowRight) {
                self.playhead = self.playhead + frame;
            }
            if i.key_pressed(Key::Home) {
                self.playhead = Time::ZERO;
            }
            if i.key_pressed(Key::End) {
                self.playhead = sequence.duration();
            }
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, lang: Lang, snapshot: &Snapshot) {
        let t = |key: &'static str| i18n::text(lang, key);
        let sequence = snapshot.project.main();
        let settings = &sequence.settings;
        let frame = settings.fps.frame();

        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(timecode(self.playhead, settings.fps)).monospace().size(15.0));
                ui.label(
                    egui::RichText::new(format!("/ {}", timecode(sequence.duration(), settings.fps)))
                        .monospace()
                        .weak(),
                );
                ui.add_space(12.0);
                if icons::button(ui, Icon::Start, t("viewer.start")).clicked() {
                    self.playhead = Time::ZERO;
                }
                if icons::button(ui, Icon::Previous, t("viewer.previous")).clicked() {
                    self.playhead = self.playhead - frame;
                }
                if icons::button(ui, Icon::Next, t("viewer.next")).clicked() {
                    self.playhead = self.playhead + frame;
                }
                if icons::button(ui, Icon::End, t("viewer.end")).clicked() {
                    self.playhead = sequence.duration();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_label(t("viewer.preview")).selected_text(t(self.preview.key())).show_ui(
                        ui,
                        |ui| {
                            for preview in Preview::ALL {
                                ui.selectable_value(&mut self.preview, preview, t(preview.key()));
                            }
                        },
                    );
                });
            });
        });

        // Avertissements et échec, sous la barre.
        let mut notes: Vec<String> = self.failure.iter().map(|f| format!("{} {f}", t("viewer.failed"))).collect();
        if let Some(shown) = &self.shown {
            notes.extend(shown.warnings.iter().cloned());
        }
        for note in &notes {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.colored_label(theme::ACCENT, note);
            });
        }

        // L'image, aux proportions de la séquence, la plus grande possible.
        let area = ui.available_rect_before_wrap().shrink(12.0);
        let ratio = settings.width.max(1) as f32 / settings.height.max(1) as f32;
        let size = if area.width() / area.height().max(1.0) > ratio {
            egui::vec2(area.height() * ratio, area.height())
        } else {
            egui::vec2(area.width(), area.width() / ratio)
        };
        let rect = egui::Rect::from_center_size(area.center(), size);
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        let id = match &self.texture {
            Some(Texture::Native(id)) => Some(*id),
            Some(Texture::Copied(handle)) => Some(handle.id()),
            None => None,
        };
        if let Some(id) = id {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(id, rect, uv, Color32::WHITE);
        }
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(60)), egui::StrokeKind::Outside);
        // Au survol : taille rendue et temps de rendu (budget : 16 ms en 1080p).
        if let Some(shown) = &self.shown {
            let ms = shown.elapsed.as_secs_f64() * 1000.0;
            let (w, h) = (shown.image.width, shown.image.height);
            ui.interact(rect, ui.scope_id().with("image"), egui::Sense::hover())
                .on_hover_text(format!("{w} × {h} · {ms:.1} ms"));
        }
    }
}

impl Drop for ViewerPanel {
    fn drop(&mut self) {
        if let (Some(state), Some(Texture::Native(id))) = (&self.render_state, &self.texture) {
            state.renderer.write().free_texture(id);
        }
    }
}
