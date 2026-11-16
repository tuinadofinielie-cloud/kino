//! Le panneau Terminal : un programme au choix (PowerShell, Claude Code,
//! Codex…) lancé dans le dossier du projet, avec `KINO_AGENT` pour qu'un agent
//! se branche sur Kino. Quand le panneau a la main, tout le clavier va au
//! programme (Ctrl+C compris) et les raccourcis de Kino ne passent pas.

use crate::i18n::{self, Lang};
use crate::terminal::{self, Program, Terminal};
use eframe::egui::{self, Color32, FontId, Sense};
use std::path::PathBuf;
use std::sync::Arc;

/// Taille du texte du terminal.
const FONT_SIZE: f32 = 13.0;
/// Hauteur minimale de l'écran du terminal (une douzaine de lignes).
const MIN_HEIGHT: f32 = 220.0;

/// Ce qu'il faut pour lancer un programme, fourni par l'application.
pub struct Launch {
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub notify: Arc<dyn Fn() + Send + Sync>,
}

pub struct TerminalPanel {
    pub terminal: Option<Terminal>,
    pub programs: Vec<Program>,
    pub chosen: usize,
    /// Le panneau a la main : le clavier va au programme.
    pub focused: bool,
    /// Donner la main au terminal à la prochaine image (ouvert par Ctrl+T).
    pub want_focus: bool,
    /// « Brancher Kino… » cliqué : l'application ouvre la fenêtre.
    pub connect_requested: bool,
    pub message: Option<String>,
    id: egui::Id,
}

impl Default for TerminalPanel {
    fn default() -> TerminalPanel {
        TerminalPanel {
            terminal: None,
            programs: terminal::default_programs(),
            chosen: 0,
            focused: false,
            want_focus: false,
            connect_requested: false,
            message: None,
            id: egui::Id::unique("kino-terminal"),
        }
    }
}

impl TerminalPanel {
    /// Lance le programme choisi (en remplace un éventuel autre).
    pub fn start(&mut self, launch: Launch, size: (u16, u16)) {
        let Some(program) = self.programs.get(self.chosen).cloned() else { return };
        self.terminal = None;
        match Terminal::spawn(&program, launch.cwd, &launch.env, size, launch.notify) {
            Ok(t) => {
                tracing::info!("terminal : {} lancé", program.command);
                self.terminal = Some(t);
                self.message = None;
            }
            Err(e) => {
                tracing::warn!("{e}");
                self.message = Some(e);
            }
        }
    }

    /// Rend la main au reste de l'interface (le panneau n'est plus affiché).
    pub fn blur(&mut self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.surrender_focus(self.id));
        self.focused = false;
        self.want_focus = false;
    }

    /// Prend dans les événements de l'image ceux du programme, avant que le
    /// reste de l'interface les voie. À appeler au début de l'image.
    /// `reserved` : raccourcis qui restent à Kino (celui qui quitte le terminal).
    pub fn take_input(&mut self, ctx: &egui::Context, reserved: &[egui::KeyboardShortcut]) {
        let focused = self.focused && ctx.memory(|m| m.has_focus(self.id));
        self.focused = focused;
        let Some(term) = self.terminal.as_ref().filter(|t| focused && !t.exited()) else { return };
        let (application_cursor, bracketed) = {
            let parser = term.parser();
            (parser.screen().application_cursor(), parser.screen().bracketed_paste())
        };
        let mut bytes = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                match event {
                    egui::Event::Text(text) => bytes.extend_from_slice(text.as_bytes()),
                    egui::Event::Paste(text) => bytes.extend(terminal::paste_bytes(text, bracketed)),
                    // egui change Ctrl+C et Ctrl+X en copier / couper : pour le programme, ce sont les caractères de contrôle.
                    egui::Event::Copy => bytes.push(0x03),
                    egui::Event::Cut => bytes.push(0x18),
                    egui::Event::Key { key, modifiers, .. }
                        if reserved
                            .iter()
                            .any(|s| s.logical_key == *key && modifiers.matches_logically(s.modifiers)) =>
                    {
                        return true;
                    }
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        match terminal::key_bytes(*key, *modifiers, application_cursor) {
                            Some(b) => bytes.extend(b),
                            None => return true,
                        }
                    }
                    egui::Event::Key { pressed: false, .. } => {}
                    _ => return true,
                }
                false
            });
        });
        if !bytes.is_empty() {
            term.scroll(-(i32::MAX / 2));
            term.write(&bytes);
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, lang: Lang, launch: impl FnOnce() -> Launch) {
        let t = |key| i18n::text(lang, key);
        let mut start = false;
        ui.horizontal(|ui| {
            let names: Vec<String> = self.programs.iter().map(|p| p.name.clone()).collect();
            let label = ui.label(t("terminal.program"));
            egui::ComboBox::from_id_salt("terminal-programme")
                .selected_text(names.get(self.chosen).cloned().unwrap_or_default())
                .show_ui(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.chosen, i, name);
                    }
                })
                .response
                .labelled_by(label.id);
            let running = self.terminal.as_ref().is_some_and(|t| !t.exited());
            if ui.button(if running { t("terminal.restart") } else { t("terminal.start") }).clicked() {
                start = true;
            }
            if running && ui.button(t("terminal.stop")).clicked() {
                if let Some(term) = &mut self.terminal {
                    term.kill();
                }
            }
            if ui.button(t("terminal.connect")).clicked() {
                self.connect_requested = true;
            }
            if let Some(term) = &self.terminal {
                let state = if term.exited() { t("terminal.exited") } else { t("terminal.running") };
                ui.label(egui::RichText::new(format!("{} · {state}", term.program.command)).weak());
            }
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
        });

        let font = FontId::monospace(FONT_SIZE);
        let cell = ui.fonts_mut(|f| egui::vec2(f.glyph_width(&font, 'M'), f.row_height(&font)));
        // Une vraie hauteur même quand le panneau du bas est réduit : il s'agrandit pour la contenir.
        let size = egui::vec2(ui.available_width(), ui.available_height().max(MIN_HEIGHT));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let screen_label = t("terminal.screen");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Terminal, true, screen_label));
        let rows = ((rect.height() - 8.0) / cell.y).floor().max(2.0) as u16;
        let cols = ((rect.width() - 8.0) / cell.x).floor().max(10.0) as u16;
        if start {
            self.start(launch(), (rows, cols));
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, BACKGROUND);
        if response.clicked() || std::mem::take(&mut self.want_focus) {
            response.request_focus();
            self.focused = true;
        }
        let has_focus = response.has_focus();
        if has_focus {
            // Tab, flèches et Échap vont au programme, pas à la navigation d'egui.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
                )
            });
        }
        // `response` porte l'identifiant d'egui ; on garde le nôtre pour `take_input`.
        self.id = response.id;
        self.focused = has_focus;
        if has_focus {
            painter.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, crate::theme::ACCENT), egui::StrokeKind::Inside);
        }

        let Some(term) = &self.terminal else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                t("terminal.empty"),
                FontId::proportional(13.0),
                ui.visuals().weak_text_color(),
            );
            return;
        };
        term.resize(rows, cols);
        if response.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.5 {
                term.scroll((wheel / cell.y).round() as i32);
            }
        }
        let parser = term.parser();
        paint_screen(&painter, rect.min + egui::vec2(4.0, 4.0), cell, &font, parser.screen(), has_focus);
    }
}

const BACKGROUND: Color32 = Color32::from_rgb(18, 18, 20);
const FOREGROUND: Color32 = Color32::from_rgb(220, 220, 220);

/// Les 16 couleurs de base (palette proche de celle du terminal de Windows).
const BASE: [Color32; 16] = [
    Color32::from_rgb(12, 12, 12),
    Color32::from_rgb(197, 15, 31),
    Color32::from_rgb(19, 161, 14),
    Color32::from_rgb(193, 156, 0),
    Color32::from_rgb(0, 55, 218),
    Color32::from_rgb(136, 23, 152),
    Color32::from_rgb(58, 150, 221),
    Color32::from_rgb(204, 204, 204),
    Color32::from_rgb(118, 118, 118),
    Color32::from_rgb(231, 72, 86),
    Color32::from_rgb(22, 198, 12),
    Color32::from_rgb(249, 241, 165),
    Color32::from_rgb(59, 120, 255),
    Color32::from_rgb(180, 0, 158),
    Color32::from_rgb(97, 214, 214),
    Color32::from_rgb(242, 242, 242),
];

/// Une couleur du terminal : 16 de base, cube 6×6×6, gris, ou RVB.
pub fn color(c: vt100::Color, default: Color32) -> Color32 {
    match c {
        vt100::Color::Default => default,
        vt100::Color::Idx(i) if i < 16 => BASE[i as usize],
        vt100::Color::Idx(i) if i < 232 => {
            let i = i - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        vt100::Color::Idx(i) => {
            let v = 8 + (i - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

/// Dessine la grille : fonds par cellule, texte par suites de même style, curseur.
pub fn paint_screen(
    painter: &egui::Painter,
    origin: egui::Pos2,
    cell: egui::Vec2,
    font: &FontId,
    screen: &vt100::Screen,
    focused: bool,
) {
    let (rows, cols) = screen.size();
    for row in 0..rows.get() {
        let y = origin.y + row as f32 * cell.y;
        let mut job = egui::text::LayoutJob::default();
        for col in 0..cols.get() {
            let Some(c) = screen.cell(row, col) else { continue };
            if c.is_wide_continuation() {
                continue;
            }
            let (mut fg, mut bg) = (color(c.fgcolor(), FOREGROUND), color(c.bgcolor(), BACKGROUND));
            if c.bold() {
                if let vt100::Color::Idx(i) = c.fgcolor() {
                    if i < 8 {
                        fg = BASE[i as usize + 8];
                    }
                }
            }
            if c.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if c.dim() {
                fg = fg.gamma_multiply(0.6);
            }
            let width = if c.is_wide() { 2.0 } else { 1.0 };
            if bg != BACKGROUND {
                let at = egui::pos2(origin.x + col as f32 * cell.x, y);
                painter.rect_filled(egui::Rect::from_min_size(at, egui::vec2(cell.x * width, cell.y)), 0.0, bg);
            }
            let text = if c.has_contents() { c.contents() } else { " " };
            let format = egui::TextFormat {
                font_id: font.clone(),
                color: fg,
                italics: c.italic(),
                underline: if c.underline() { egui::Stroke::new(1.0, fg) } else { egui::Stroke::NONE },
                ..Default::default()
            };
            job.append(text, 0.0, format);
        }
        job.wrap.max_width = f32::INFINITY;
        let galley = painter.layout_job(job);
        painter.galley(egui::pos2(origin.x, y), galley, FOREGROUND);
    }
    if !screen.hide_cursor() && screen.scrollback() == 0 {
        let (row, col) = screen.cursor_position();
        let at = egui::pos2(origin.x + col as f32 * cell.x, origin.y + row as f32 * cell.y);
        let rect = egui::Rect::from_min_size(at, cell);
        if focused {
            painter.rect_filled(rect, 0.0, FOREGROUND.gamma_multiply(0.7));
        } else {
            painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, FOREGROUND), egui::StrokeKind::Inside);
        }
    }
}
