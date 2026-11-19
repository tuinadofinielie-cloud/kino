//! Le panneau de la visionneuse : tête de lecture, résolution d'aperçu, image
//! rendue par le fil de [`crate::viewer`], avertissements du rendu.

use crate::actions::{Action, Keymap};
use crate::i18n::{self, Lang};
use crate::icons::{self, Icon};
use crate::playback::{Playback, Preroll, Stats, Transport, WallTransport};
use crate::theme;
use crate::viewer::{timecode, Job, Outcome, Preview, Shown, Viewer};
use eframe::egui::{self, Color32, Stroke};
use kino_core::Time;
use kino_render::{Effects, Gpu};
use kino_session::Snapshot;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Attente maximale de la première image avant de lancer le son et l'horloge quand même.
const PREROLL_MAX: Duration = Duration::from_secs(2);

/// Où l'image s'affiche : directement depuis la carte (egui dessine sur la
/// même), ou recopiée en mémoire (tests, interface sans carte partagée).
enum Texture {
    Native(egui::TextureId),
    Copied(egui::TextureHandle),
}

pub struct ViewerPanel {
    viewer: Viewer,
    gpu: Arc<Gpu>,
    effects: Arc<Effects>,
    /// La lecture en cours.
    playing: Option<Playback>,
    /// L'horloge de la lecture en cours, arrêtée tant que sa première image n'est pas prête.
    preroll: Option<(Arc<Preroll>, Instant)>,
    /// La tête de lecture telle que la lecture l'a posée : si elle a bougé
    /// d'ailleurs (clic sur la règle, image suivante…), on repart de là.
    played_to: Time,
    /// Les proxys prêts, si l'option est active.
    proxies: Option<Arc<kino_render::ProxyMap>>,
    /// Le son et l'horloge de la lecture.
    transport: Arc<dyn Transport>,
    /// Vitesse de la lecture en cours (négatif : à l'envers).
    speed: i32,
    /// Niveaux affichés par les vumètres (crêtes qui retombent doucement).
    levels: [f32; 2],
    render_state: Option<egui_wgpu::RenderState>,
    /// Le contexte egui, connu à la première image : le fil s'en sert pour
    /// demander un nouvel affichage quand une image est prête.
    repaint: Arc<Mutex<Option<egui::Context>>>,
    pub playhead: Time,
    pub preview: Preview,
    texture: Option<Texture>,
    /// L'image affichée (gardée tant qu'egui l'utilise).
    shown: Option<Shown>,
    /// Numéro de l'image affichée : change à chaque nouvelle image.
    serial: u64,
    failure: Option<String>,
}

impl ViewerPanel {
    /// `render_state` : celui d'eframe quand l'interface dessine sur la carte
    /// de `gpu` ; `None` : les images sont recopiées en mémoire.
    pub fn new(gpu: Arc<Gpu>, effects: Arc<Effects>, render_state: Option<egui_wgpu::RenderState>) -> ViewerPanel {
        let repaint: Arc<Mutex<Option<egui::Context>>> = Arc::default();
        let notify = {
            let repaint = Arc::clone(&repaint);
            Box::new(move || {
                if let Some(ctx) = repaint.lock().ok().and_then(|c| c.clone()) {
                    ctx.request_repaint();
                }
            })
        };
        let viewer = Viewer::start(Arc::clone(&gpu), Arc::clone(&effects), render_state.is_none(), notify);
        ViewerPanel {
            viewer,
            gpu,
            effects,
            playing: None,
            preroll: None,
            played_to: Time::ZERO,
            transport: Arc::new(WallTransport),
            proxies: None,
            speed: 1,
            levels: [0.0; 2],
            render_state,
            repaint,
            playhead: Time::ZERO,
            preview: Preview::default(),
            texture: None,
            shown: None,
            serial: 0,
            failure: None,
        }
    }

    /// L'image affichée, s'il y en a une.
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// Numéro de l'image affichée (pour ne recalculer ce qui en dépend qu'à chaque nouvelle image).
    pub fn serial(&self) -> u64 {
        self.serial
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

    /// Change ce qui donne le son et l'horloge (le moteur audio, ou un faux pour les tests).
    /// Les proxys à utiliser pour les images suivantes (`None` : les originaux).
    pub fn set_proxies(&mut self, proxies: Option<Arc<kino_render::ProxyMap>>) {
        self.proxies = proxies;
    }

    pub fn set_transport(&mut self, transport: Arc<dyn Transport>) {
        self.stop();
        self.transport = transport;
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// Vitesse de la lecture en cours (négatif : à l'envers) ; `None` à l'arrêt.
    pub fn speed(&self) -> Option<i32> {
        self.playing.as_ref().map(|_| self.speed)
    }

    /// Les niveaux des vumètres (crêtes, 1 = pleine échelle).
    pub fn levels(&self) -> [f32; 2] {
        self.levels
    }

    /// Arrête la lecture (et le son) ; la tête de lecture reste où elle est.
    pub fn stop(&mut self) {
        self.preroll = None;
        if self.playing.take().is_some() {
            self.transport.stop();
        }
    }

    /// L, ou J à l'envers (`forward` faux) : lit dans ce sens, puis double la
    /// vitesse à chaque appui (jusqu'à 8). Changer de sens repart à vitesse 1.
    pub fn shuttle(&mut self, snapshot: &Snapshot, forward: bool) {
        let sign = if forward { 1 } else { -1 };
        let speed = match self.speed() {
            Some(s) if s.signum() == sign => (s * 2).clamp(-8, 8),
            _ => sign,
        };
        let sequence = snapshot.project.main();
        let end = sequence.duration();
        let last = sequence.settings.fps.snap_down(end - Time(1)).max(Time::ZERO);
        let from = match &self.playing {
            Some(p) => sequence.settings.fps.snap_down(p.now()),
            None if forward && self.playhead >= last => Time::ZERO,
            None => self.playhead,
        };
        if end == Time::ZERO || (!forward && from == Time::ZERO) {
            return;
        }
        self.speed = speed;
        self.start_playing(snapshot, from);
    }

    /// Ce que compte la lecture en cours.
    pub fn stats(&self) -> Option<Stats> {
        self.playing.as_ref().map(Playback::stats)
    }

    /// Lance ou arrête la lecture. Au bout de la séquence, elle repart du début.
    pub fn toggle_play(&mut self, snapshot: &Snapshot) {
        if self.playing.is_some() {
            self.stop();
            return;
        }
        self.speed = 1;
        let sequence = snapshot.project.main();
        let end = sequence.duration();
        if end == Time::ZERO {
            return;
        }
        if self.playhead >= sequence.settings.fps.snap_down(end - Time(1)) {
            self.playhead = Time::ZERO;
        }
        self.start_playing(snapshot, self.playhead);
    }

    fn start_playing(&mut self, snapshot: &Snapshot, from: Time) {
        // L'ancien son se tait tout de suite : le nouveau attend sa première image.
        self.stop();
        let job = Job {
            project: Arc::clone(&snapshot.project),
            revision: snapshot.revision,
            sequence_id: snapshot.project.main().id,
            at: from,
            preview: self.preview,
            proxies: self.proxies.clone(),
        };
        let repaint = Arc::clone(&self.repaint);
        let notify = Box::new(move || {
            if let Some(ctx) = repaint.lock().ok().and_then(|c| c.clone()) {
                ctx.request_repaint();
            }
        });
        let (gpu, effects) = (Arc::clone(&self.gpu), self.effects.current());
        let copy = self.render_state.is_none();
        // Le son et l'horloge partiront avec la première image (voir `advance`).
        let preroll = Arc::new(Preroll::new(from));
        let clock = Arc::clone(&preroll) as Arc<dyn crate::playback::Clock>;
        self.playing = Some(Playback::start(gpu, effects, job, clock, self.speed < 0, copy, notify));
        self.preroll = Some((preroll, Instant::now()));
        self.playhead = from;
        self.played_to = from;
    }

    /// Pendant la lecture : la tête de lecture suit l'horloge, l'image de
    /// l'instant est montrée. Vrai si la lecture continue.
    fn advance(&mut self, ctx: &egui::Context, snapshot: &Snapshot) -> bool {
        let Some(playing) = &self.playing else { return false };
        let job = playing.job();
        let moved = self.playhead != self.played_to;
        let edited = !Arc::ptr_eq(&job.project, &snapshot.project) || job.revision != snapshot.revision;
        if moved || edited || job.preview != self.preview {
            // Repartir du nouvel endroit, ou du même avec le projet modifié.
            let from = if moved { self.playhead } else { playing.now() };
            self.start_playing(snapshot, from);
        }
        let fps = snapshot.project.main().settings.fps;
        let first = self.playing.as_mut().and_then(Playback::take);
        let ready = first.is_some();
        if let Some(shown) = first {
            self.accept(ctx, Outcome::Shown(shown));
        }
        // Première image prête (ou trop attendue, ou impossible) : le temps part.
        if let Some((preroll, since)) = &self.preroll {
            let playing = self.playing.as_ref().expect("en cours");
            if !preroll.started() && (ready || playing.failure().is_some() || since.elapsed() >= PREROLL_MAX) {
                preroll.go(self.transport.play(playing.job(), self.speed));
            }
        }
        let playing = self.playing.as_ref().expect("en cours");
        if let Some(failure) = playing.failure() {
            self.failure = Some(failure.to_owned());
        }
        if playing.finished() {
            // La dernière image (la première, à l'envers) reste à l'écran.
            let end = snapshot.project.main().duration();
            let reverse = playing.reverse();
            self.playhead = if reverse { Time::ZERO } else { fps.snap_down(end - Time(1)).max(Time::ZERO) };
            self.stop();
            return false;
        }
        let now = playing.now();
        self.playhead = fps.snap_down(now);
        self.played_to = self.playhead;
        // Redessiner pour l'image suivante (le fil réveille aussi l'interface).
        let wait = (playing.next_frame_after(now) - now).as_secs();
        ctx.request_repaint_after(Duration::from_secs_f64(wait.clamp(0.001, 0.1)));
        true
    }

    /// Demande l'image de la tête de lecture et prend celles qui sont arrivées.
    pub fn update(&mut self, ctx: &egui::Context, snapshot: &Snapshot) {
        if let Ok(mut repaint) = self.repaint.lock() {
            repaint.get_or_insert_with(|| ctx.clone());
        }
        // Les crêtes reçues, et une retombée douce (environ 20 dB par seconde).
        let peaks = self.transport.levels().unwrap_or([0.0; 2]);
        let fall = 0.1f32.powf(ctx.input(|i| i.stable_dt).min(0.1));
        for (shown, peak) in self.levels.iter_mut().zip(peaks) {
            *shown = peak.max(*shown * fall);
            if *shown < 1e-4 {
                *shown = 0.0;
            } else {
                ctx.request_repaint();
            }
        }
        if self.advance(ctx, snapshot) {
            // Les images fixes demandées avant la lecture ne servent plus.
            let _ = self.viewer.poll();
            return;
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
            proxies: self.proxies.clone(),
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
        self.serial += 1;
    }

    /// Avance (ou recule) la tête de lecture de `frames` images.
    pub fn step(&mut self, snapshot: &Snapshot, frames: i64) {
        let frame = snapshot.project.main().settings.fps.frame();
        for _ in 0..frames.unsigned_abs() {
            self.playhead = if frames < 0 { self.playhead - frame } else { self.playhead + frame };
        }
    }

    pub fn go_to_start(&mut self) {
        self.playhead = Time::ZERO;
    }

    pub fn go_to_end(&mut self, snapshot: &Snapshot) {
        self.playhead = snapshot.project.main().duration();
    }

    pub fn show(&mut self, ui: &mut egui::Ui, lang: Lang, snapshot: &Snapshot, keymap: &Keymap) {
        let t = |key: &'static str| i18n::text(lang, key);
        let hint = |key, action| keymap.hint(lang, key, action);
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
                let (icon, key) =
                    if self.playing.is_some() { (Icon::Pause, "viewer.pause") } else { (Icon::Play, "viewer.play") };
                if icons::button(ui, icon, &hint(key, Action::PlayPause)).clicked() {
                    self.toggle_play(snapshot);
                }
                ui.add_space(6.0);
                if icons::button(ui, Icon::Start, &hint("viewer.start", Action::GoToStart)).clicked() {
                    self.playhead = Time::ZERO;
                }
                if icons::button(ui, Icon::Previous, &hint("viewer.previous", Action::PreviousFrame)).clicked() {
                    self.playhead = self.playhead - frame;
                }
                if icons::button(ui, Icon::Next, &hint("viewer.next", Action::NextFrame)).clicked() {
                    self.playhead = self.playhead + frame;
                }
                if icons::button(ui, Icon::End, &hint("viewer.end", Action::GoToEnd)).clicked() {
                    self.playhead = sequence.duration();
                }
                if let Some(stats) = self.stats() {
                    ui.add_space(8.0);
                    let dropped = stats.skipped + stats.late;
                    let mut text = format!("{:.1} {}", stats.fps, t("viewer.fps"));
                    if self.speed != 1 {
                        text = format!("×{} · {text}", self.speed);
                    }
                    if dropped > 0 {
                        text += &format!(" · {dropped} {}", t("viewer.dropped"));
                    }
                    let detail = format!(
                        "{} {} · {} {} · {} {}",
                        stats.skipped,
                        t("viewer.skipped"),
                        stats.late,
                        t("viewer.late"),
                        self.transport.underruns(),
                        t("viewer.underruns")
                    );
                    ui.label(egui::RichText::new(text).monospace().weak()).on_hover_text(detail);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    meters(ui, self.levels, t("viewer.levels"));
                    ui.add_space(8.0);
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

/// Deux vumètres (gauche en haut, droite en bas), de -60 dB à 0 dB ; rouges à
/// pleine échelle (le son sera écrêté à l'export).
fn meters(ui: &mut egui::Ui, levels: [f32; 2], label: &str) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(90.0, 14.0), egui::Sense::hover());
    let painter = ui.painter();
    for (i, level) in levels.iter().enumerate() {
        let top = rect.top() + i as f32 * 8.0;
        let bar = egui::Rect::from_min_size(egui::pos2(rect.left(), top), egui::vec2(rect.width(), 6.0));
        painter.rect_filled(bar, 1.0, Color32::from_gray(35));
        let db = 20.0 * level.max(1e-6).log10();
        let fill = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        let color = if *level >= 1.0 {
            Color32::from_rgb(230, 60, 50)
        } else if db > -6.0 {
            Color32::from_rgb(230, 190, 60)
        } else {
            Color32::from_rgb(80, 190, 110)
        };
        let lit = egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * fill, bar.height()));
        painter.rect_filled(lit, 1.0, color);
    }
    let db = |l: f32| if l > 1e-6 { format!("{:.1} dB", 20.0 * l.log10()) } else { "-∞".into() };
    response.on_hover_text(format!("{label} : {} / {}", db(levels[0]), db(levels[1])));
}

impl Drop for ViewerPanel {
    fn drop(&mut self) {
        self.stop();
        if let (Some(state), Some(Texture::Native(id))) = (&self.render_state, &self.texture) {
            state.renderer.write().free_texture(id);
        }
    }
}
