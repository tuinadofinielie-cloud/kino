//! Le panneau de la timeline, en affichage : règle et repères, pistes,
//! clips (nom, vignette, forme d'onde), transitions, tête de lecture, zoom et
//! défilement. Le montage à la souris arrive à l'étape suivante.
//!
//! Molette : avancer ou reculer dans le temps ; Ctrl+molette : zoom autour de
//! la souris ; Alt+molette : faire défiler les pistes. Un clic ou un glissé
//! sur la règle place la tête de lecture.

use crate::i18n::{self, Lang};
use crate::library_ui::{FileStatus, LibraryPanel};
use crate::theme;
use crate::timeline::{rows, rows_height, ruler_steps, ticks, TimeView};
use crate::viewer::timecode;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke};
use kino_core::{Clip, Generator, Marker, MarkerColor, Project, Sequence, Source, Speed, Time, TrackKind, Value};
use kino_session::Snapshot;
use std::path::Path;

/// Largeur de la colonne des noms de pistes.
const HEADER_WIDTH: f32 = 120.0;
const RULER_HEIGHT: f32 = 26.0;
/// Bande du nom en haut d'un clip.
const LABEL_HEIGHT: f32 = 16.0;
/// Écart minimal entre deux timecodes de la règle.
const MAJOR_MIN_PX: f32 = 100.0;
/// Facteur d'un clic sur « + » ou « − ».
const ZOOM_STEP: f32 = 1.5;

pub struct TimelinePanel {
    pub view: TimeView,
    /// Ajustée une fois, quand la séquence a une durée pour la première fois.
    fitted: bool,
    /// Tête de lecture à l'image précédente : si elle a bougé (flèches,
    /// boutons de la visionneuse), la vue la suit.
    last_playhead: Time,
    /// Défilement vertical des pistes, en pixels.
    scroll_y: f32,
    /// Le glissé en cours a commencé sur la règle.
    scrubbing: bool,
    /// Largeur de la zone des pistes à la dernière image.
    width: f32,
    /// Règle et zone des pistes à la dernière image (tests).
    pub ruler: Rect,
    pub lanes: Rect,
}

impl Default for TimelinePanel {
    fn default() -> TimelinePanel {
        TimelinePanel {
            view: TimeView::default(),
            fitted: false,
            last_playhead: Time::ZERO,
            scroll_y: 0.0,
            scrubbing: false,
            width: 0.0,
            ruler: Rect::NOTHING,
            lanes: Rect::NOTHING,
        }
    }
}

impl TimelinePanel {
    /// Largeur de la zone des pistes à la dernière image (0 avant la première).
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        snapshot: &Snapshot,
        library: &LibraryPanel,
        playhead: &mut Time,
    ) {
        let t = |key| i18n::text(lang, key);
        let sequence = snapshot.project.main();
        ui.horizontal(|ui| {
            ui.heading(t("panel.timeline"));
            ui.label(egui::RichText::new(&sequence.name).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let center = self.width / 2.0;
                if ui.button(t("timeline.fit")).on_hover_text(t("timeline.fit_hint")).clicked() {
                    self.view.fit(sequence.duration(), self.width);
                }
                if ui.button("+").on_hover_text(t("timeline.zoom_in")).clicked() {
                    self.view.zoom(ZOOM_STEP, center);
                }
                if ui.button("-").on_hover_text(t("timeline.zoom_out")).clicked() {
                    self.view.zoom(1.0 / ZOOM_STEP, center);
                }
            });
        });
        ui.separator();
        if sequence.tracks.is_empty() {
            ui.label(egui::RichText::new(t("timeline.empty")).weak());
            return;
        }

        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ruler = Rect::from_min_max(
            Pos2::new(rect.left() + HEADER_WIDTH, rect.top()),
            Pos2::new(rect.right(), rect.top() + RULER_HEIGHT),
        );
        let lanes = Rect::from_min_max(Pos2::new(ruler.left(), ruler.bottom()), rect.right_bottom());
        let headers = Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), Pos2::new(lanes.left(), rect.bottom()));
        self.width = lanes.width();
        (self.ruler, self.lanes) = (ruler, lanes);
        let rows = rows(sequence);

        self.handle_input(ui, &response, ruler, lanes, rows_height(&rows), sequence, playhead);

        let painter = ui.painter_at(rect);
        let visuals = ui.visuals().clone();
        painter.rect_filled(lanes, 0.0, visuals.extreme_bg_color);
        painter.rect_filled(
            Rect::from_min_max(rect.min, Pos2::new(lanes.left(), ruler.bottom())),
            0.0,
            visuals.panel_fill,
        );
        let mut hover = None;
        let pointer = response.hover_pos();

        for row in &rows {
            let top = lanes.top() + row.top - self.scroll_y;
            let lane = Rect::from_min_max(Pos2::new(lanes.left(), top), Pos2::new(lanes.right(), top + row.height));
            let header =
                Rect::from_min_max(Pos2::new(headers.left(), top), Pos2::new(headers.right() - 1.0, top + row.height));
            if lane.bottom() < lanes.top() || lane.top() > lanes.bottom() {
                continue;
            }
            let track = &sequence.tracks[row.track];
            painter.with_clip_rect(lanes).rect_filled(lane, 0.0, visuals.faint_bg_color.gamma_multiply(0.6));
            self.track_header(&painter.with_clip_rect(headers), header, track, lang, &visuals);
            if track.locked {
                hatch(&painter.with_clip_rect(lane.intersect(lanes)), lane, Color32::from_white_alpha(10));
            }
            for clip in &track.clips {
                let from = lanes.left() + self.view.x(clip.start);
                let to = lanes.left() + self.view.x(clip.end());
                if to < lanes.left() || from > lanes.right() {
                    continue;
                }
                let area = Rect::from_min_max(
                    Pos2::new(from, lane.top() + 1.0),
                    Pos2::new(to.max(from + 1.0), lane.bottom() - 1.0),
                );
                let clip_painter = painter.with_clip_rect(area.intersect(lanes));
                self.clip(&clip_painter, area, lanes, clip, track.kind, &snapshot.project, library, lang, track.muted);
                if pointer.is_some_and(|p| area.intersect(lanes).contains(p)) {
                    hover = Some(clip_details(&snapshot.project, sequence, clip, lang));
                }
            }
            for transition in &track.transitions {
                let Some(left) = track.clips.iter().find(|c| c.id == transition.left) else { continue };
                let cut = left.end();
                let from = lanes.left() + self.view.x(cut - transition.before());
                let to = lanes.left() + self.view.x(cut + transition.after());
                let area = Rect::from_min_max(
                    Pos2::new(from, lane.top() + LABEL_HEIGHT),
                    Pos2::new(to.max(from + 4.0), lane.bottom() - 3.0),
                );
                let p = painter.with_clip_rect(lanes);
                p.rect(
                    area,
                    3.0,
                    Color32::from_white_alpha(46),
                    Stroke::new(1.0, Color32::from_white_alpha(170)),
                    egui::StrokeKind::Inside,
                );
                let stroke = Stroke::new(1.0, Color32::from_white_alpha(150));
                p.line_segment([area.left_top(), area.right_bottom()], stroke);
                p.line_segment([area.left_bottom(), area.right_top()], stroke);
                if pointer.is_some_and(|p| area.contains(p)) {
                    let duration = timecode(transition.duration, sequence.settings.fps);
                    hover = Some(format!(
                        "{} : {}\n{} {duration}",
                        t("timeline.transition"),
                        transition.kind,
                        t("clip.duration")
                    ));
                }
            }
        }

        self.ruler(&painter.with_clip_rect(ruler), ruler, sequence, &visuals);
        for marker in &sequence.markers {
            let x = ruler.left() + self.view.x(marker.time);
            let width = self.view.x(marker.time + marker.duration) - self.view.x(marker.time);
            let flag = Rect::from_min_size(Pos2::new(x, ruler.bottom() - 9.0), egui::vec2(width.max(8.0), 7.0));
            if flag.right() < ruler.left() || flag.left() > ruler.right() {
                continue;
            }
            painter.with_clip_rect(ruler).rect_filled(flag, 2.0, marker_color(marker.color));
            if pointer.is_some_and(|p| flag.expand(2.0).contains(p)) {
                hover = Some(marker_text(marker, sequence));
            }
        }

        // Fin de la séquence, puis tête de lecture par-dessus tout.
        let end = lanes.left() + self.view.x(sequence.duration());
        if (lanes.left()..=lanes.right()).contains(&end) {
            painter.vline(end, lanes.y_range(), Stroke::new(1.0, Color32::from_white_alpha(40)));
        }
        let x = lanes.left() + self.view.x(*playhead);
        if (lanes.left() - 6.0..=lanes.right() + 6.0).contains(&x) {
            let p = painter.with_clip_rect(Rect::from_min_max(ruler.left_top(), rect.right_bottom()));
            p.vline(x, ruler.top()..=rect.bottom(), Stroke::new(1.5, theme::ACCENT));
            let head = vec![
                Pos2::new(x - 6.0, ruler.top() + 12.0),
                Pos2::new(x + 6.0, ruler.top() + 12.0),
                Pos2::new(x, ruler.top() + 20.0),
            ];
            p.add(Shape::convex_polygon(head, theme::ACCENT, Stroke::NONE));
        }
        // Barre de défilement des pistes, s'il y en a plus que de place.
        let total = rows_height(&rows);
        if total > lanes.height() {
            let ratio = lanes.height() / total;
            let top = lanes.top() + self.scroll_y * ratio;
            let bar = Rect::from_min_size(Pos2::new(lanes.right() - 4.0, top), egui::vec2(3.0, lanes.height() * ratio));
            painter.rect_filled(bar, 1.5, Color32::from_white_alpha(60));
        }
        if let Some(text) = hover {
            response.on_hover_text_at_pointer(text);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        ruler: Rect,
        lanes: Rect,
        total_height: f32,
        sequence: &Sequence,
        playhead: &mut Time,
    ) {
        if !self.fitted && sequence.duration() > Time::ZERO && lanes.width() > 0.0 {
            self.view.fit(sequence.duration(), lanes.width());
            self.fitted = true;
        }
        if response.hovered() {
            let (zoom, scroll, alt) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers.alt));
            if zoom != 1.0 {
                let anchor = response.hover_pos().map_or(lanes.width() / 2.0, |p| (p.x - lanes.left()).max(0.0));
                self.view.zoom(zoom, anchor);
            }
            if alt {
                self.scroll_y -= scroll.y + scroll.x;
            } else {
                // Molette vers le bas : plus loin dans le temps.
                self.view.scroll(-(scroll.x + scroll.y));
            }
        }
        self.scroll_y = self.scroll_y.clamp(0.0, (total_height - lanes.height()).max(0.0));

        if response.drag_started() || response.clicked() {
            self.scrubbing = response.interact_pointer_pos().is_some_and(|p| ruler.contains(p));
        }
        let pressed = response.is_pointer_button_down_on() || response.clicked();
        if self.scrubbing && pressed {
            if let Some(pos) = response.interact_pointer_pos() {
                let t = self.view.time((pos.x - lanes.left()).max(0.0));
                *playhead = sequence.settings.fps.snap(t).clamp(Time::ZERO, sequence.duration());
            }
        } else if *playhead != self.last_playhead {
            self.view.reveal(*playhead, lanes.width());
        }
        if !pressed {
            self.scrubbing = false;
        }
        self.last_playhead = *playhead;
    }

    fn ruler(&self, painter: &egui::Painter, ruler: Rect, sequence: &Sequence, visuals: &egui::Visuals) {
        painter.rect_filled(ruler, 0.0, visuals.panel_fill);
        painter.hline(
            ruler.x_range(),
            ruler.bottom() - 0.5,
            Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
        );
        let fps = sequence.settings.fps;
        let (major, minor) = ruler_steps(fps, self.view.px_per_sec, MAJOR_MIN_PX);
        let (from, to) = (self.view.left, self.view.time(ruler.width()));
        let tick = visuals.weak_text_color();
        if let Some(minor) = minor {
            for t in ticks(minor, from, to) {
                let x = ruler.left() + self.view.x(t);
                painter.vline(x, ruler.bottom() - 5.0..=ruler.bottom(), Stroke::new(1.0, tick.gamma_multiply(0.6)));
            }
        }
        for t in ticks(major, from, to) {
            let x = ruler.left() + self.view.x(t);
            painter.vline(x, ruler.bottom() - 12.0..=ruler.bottom(), Stroke::new(1.0, tick));
            painter.text(
                Pos2::new(x + 3.0, ruler.top() + 2.0),
                Align2::LEFT_TOP,
                timecode(t, fps),
                FontId::monospace(10.0),
                tick,
            );
        }
    }

    fn track_header(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        track: &kino_core::Track,
        lang: Lang,
        visuals: &egui::Visuals,
    ) {
        painter.rect_filled(rect, 0.0, visuals.faint_bg_color);
        let kind = match track.kind {
            TrackKind::Video => i18n::text(lang, "track.video"),
            TrackKind::Audio => i18n::text(lang, "track.audio"),
        };
        let text = visuals.text_color();
        painter.text(
            rect.left_top() + egui::vec2(8.0, 6.0),
            Align2::LEFT_TOP,
            &track.name,
            FontId::proportional(13.0),
            text,
        );
        painter.text(
            rect.left_top() + egui::vec2(8.0, 24.0),
            Align2::LEFT_TOP,
            kind,
            FontId::proportional(10.0),
            visuals.weak_text_color(),
        );
        // Muet, verrouillé : un badge à droite.
        let mut x = rect.right() - 6.0;
        for (on, letter) in [
            (track.locked, i18n::text(lang, "track.locked_badge")),
            (track.muted, i18n::text(lang, "track.muted_badge")),
        ] {
            if on {
                let badge = Rect::from_min_size(Pos2::new(x - 16.0, rect.top() + 6.0), egui::vec2(16.0, 14.0));
                painter.rect_filled(badge, 3.0, theme::ACCENT.gamma_multiply(0.7));
                painter.text(badge.center(), Align2::CENTER_CENTER, letter, FontId::proportional(10.0), Color32::BLACK);
                x -= 20.0;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clip(
        &self,
        painter: &egui::Painter,
        area: Rect,
        lanes: Rect,
        clip: &Clip,
        kind: TrackKind,
        project: &Project,
        library: &LibraryPanel,
        lang: Lang,
        muted: bool,
    ) {
        let media = clip.source.media_id().and_then(|id| project.media(id));
        let missing = media.is_some_and(|m| library.status(&m.path) == Some(FileStatus::Missing));
        let fade = |c: Color32| if muted { c.gamma_multiply(0.45) } else { c };
        let base = if missing { theme::MISSING.gamma_multiply(0.55) } else { clip_color(clip, kind, project) };
        painter.rect_filled(area, 3.0, fade(base));
        let band = Rect::from_min_max(area.min, Pos2::new(area.right(), area.top() + LABEL_HEIGHT));
        painter.rect_filled(
            band,
            egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 },
            fade(Color32::from_black_alpha(70)),
        );
        let body = Rect::from_min_max(Pos2::new(area.left(), band.bottom()), area.max);

        // Une couleur unie montre sa couleur sous le nom.
        if let (Source::Generator(Generator::Solid), Some(Value::Color(c))) =
            (clip.source, clip.prop("color", Time::ZERO))
        {
            let swatch = Color32::from_rgb(
                (c.r.clamp(0.0, 1.0) * 255.0) as u8,
                (c.g.clamp(0.0, 1.0) * 255.0) as u8,
                (c.b.clamp(0.0, 1.0) * 255.0) as u8,
            );
            painter.rect_filled(body.shrink(3.0), 2.0, fade(swatch));
        }
        // La vignette au début du clip (visible même si ce début sort de la vue).
        let mut text_left = area.left();
        if let Some(thumb) = media.filter(|_| kind == TrackKind::Video).and_then(|m| library.thumbnail(&m.path)) {
            let size = thumb.size_vec2();
            let height = body.height() - 4.0;
            let width = (size.x / size.y.max(1.0) * height).min(area.width() - 4.0);
            if width > 12.0 {
                let left = area.left().max(lanes.left()).min(area.right() - width - 2.0);
                let rect = Rect::from_min_size(Pos2::new(left + 2.0, body.top() + 2.0), egui::vec2(width, height));
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(thumb.id(), rect, uv, if muted { Color32::from_gray(110) } else { Color32::WHITE });
            }
        }
        if kind == TrackKind::Audio {
            if let Some(peaks) = media.and_then(|m| library.waveform(&m.path)) {
                let wave = fade(Color32::from_rgb(150, 220, 180));
                let mid = body.center().y;
                let half = body.height() / 2.0 - 2.0;
                let (x0, x1) = (body.left().max(lanes.left()).floor(), body.right().min(lanes.right()).ceil());
                let pixel = self.view.span(1.0);
                let mut x = x0;
                while x < x1 {
                    let offset = self.view.time(x - lanes.left()) - clip.start;
                    let amp = peaks.max(clip.source_time(offset), clip.source_time(offset + pixel)) * half;
                    if amp >= 0.5 {
                        painter.rect_filled(Rect::from_x_y_ranges(x..=x + 1.0, mid - amp..=mid + amp), 0.0, wave);
                    }
                    x += 1.0;
                }
            }
        }
        // Le nom reste lisible quand le début du clip sort de la vue.
        text_left = text_left.max(lanes.left());
        let mut label = clip_name(project, clip, lang);
        if clip.speed != Speed::NORMAL {
            label.push_str(&format!("  ×{}", format!("{:.2}", clip.speed.ratio()).replace('.', ",")));
        }
        if !clip.effects.is_empty() {
            label.push_str(&format!("  fx {}", clip.effects.len()));
        }
        if clip.link.is_some() {
            label.push_str(&format!("  {}", i18n::text(lang, "clip.linked_badge")));
        }
        painter.text(
            Pos2::new(text_left + 5.0, band.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.0),
            fade(Color32::from_gray(235)),
        );
        for marker in &clip.markers {
            let x = lanes.left() + self.view.x(clip.start + marker.time);
            let tip =
                vec![Pos2::new(x - 4.0, area.top()), Pos2::new(x + 4.0, area.top()), Pos2::new(x, area.top() + 6.0)];
            painter.add(Shape::convex_polygon(tip, marker_color(marker.color), Stroke::NONE));
        }
        painter.rect_stroke(area, 3.0, Stroke::new(1.0, Color32::from_black_alpha(140)), egui::StrokeKind::Inside);
    }
}

fn hatch(painter: &egui::Painter, rect: Rect, color: Color32) {
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.bottom()), Pos2::new(x + rect.height(), rect.top())],
            Stroke::new(1.0, color),
        );
        x += 8.0;
    }
}

fn clip_color(clip: &Clip, kind: TrackKind, project: &Project) -> Color32 {
    match clip.source {
        Source::Media(id) => match project.media(id).map(|m| m.kind) {
            Some(kino_core::MediaKind::Image) => Color32::from_rgb(112, 84, 146),
            _ if kind == TrackKind::Audio => Color32::from_rgb(46, 110, 82),
            _ => Color32::from_rgb(54, 92, 138),
        },
        Source::Sequence(_) => Color32::from_rgb(138, 108, 50),
        Source::Generator(Generator::Solid) => Color32::from_rgb(78, 80, 88),
        Source::Generator(Generator::Text) => Color32::from_rgb(126, 92, 64),
        Source::Generator(Generator::Adjustment) => Color32::from_rgb(92, 96, 112),
    }
}

/// Le nom d'un clip : son fichier, sa séquence, ou son générateur (le texte
/// d'un titre).
pub fn clip_name(project: &Project, clip: &Clip, lang: Lang) -> String {
    match clip.source {
        Source::Media(id) => match project.media(id) {
            Some(m) => {
                Path::new(&m.path).file_name().map_or_else(|| m.path.clone(), |n| n.to_string_lossy().into_owned())
            }
            None => "?".into(),
        },
        Source::Sequence(id) => project.sequence(id).map_or_else(|| "?".into(), |s| s.name.clone()),
        Source::Generator(Generator::Solid) => i18n::text(lang, "gen.solid").into(),
        Source::Generator(Generator::Adjustment) => i18n::text(lang, "gen.adjustment").into(),
        Source::Generator(Generator::Text) => match clip.prop("text", Time::ZERO) {
            Some(Value::Text(text)) if !text.trim().is_empty() => text.lines().next().unwrap_or_default().to_owned(),
            _ => i18n::text(lang, "gen.text").into(),
        },
    }
}

/// L'infobulle d'un clip.
fn clip_details(project: &Project, sequence: &Sequence, clip: &Clip, lang: Lang) -> String {
    let t = |key| i18n::text(lang, key);
    let fps = sequence.settings.fps;
    let mut lines = vec![
        clip_name(project, clip, lang),
        format!("{} {}", t("clip.start"), timecode(clip.start, fps)),
        format!("{} {}", t("clip.duration"), timecode(clip.duration, fps)),
    ];
    if clip.source_in != Time::ZERO {
        lines.push(format!("{} {}", t("clip.source_in"), timecode(clip.source_in, fps)));
    }
    if clip.speed != Speed::NORMAL {
        lines.push(format!("{} ×{:.2}", t("clip.speed"), clip.speed.ratio()));
    }
    if !clip.effects.is_empty() {
        let names: Vec<_> = clip.effects.iter().map(|e| e.kind.as_str()).collect();
        lines.push(format!("{} {}", t("clip.effects"), names.join(", ")));
    }
    if clip.link.is_some() {
        lines.push(t("clip.linked").to_owned());
    }
    lines.join("\n")
}

fn marker_text(marker: &Marker, sequence: &Sequence) -> String {
    let mut text = format!("{} {}", timecode(marker.time, sequence.settings.fps), marker.name);
    if !marker.note.is_empty() {
        text.push('\n');
        text.push_str(&marker.note);
    }
    text
}

pub fn marker_color(color: MarkerColor) -> Color32 {
    match color {
        MarkerColor::Blue => Color32::from_rgb(76, 142, 236),
        MarkerColor::Red => Color32::from_rgb(226, 84, 76),
        MarkerColor::Orange => Color32::from_rgb(236, 146, 56),
        MarkerColor::Yellow => Color32::from_rgb(230, 204, 70),
        MarkerColor::Green => Color32::from_rgb(92, 190, 104),
        MarkerColor::Purple => Color32::from_rgb(160, 110, 220),
        MarkerColor::White => Color32::from_gray(230),
    }
}
