//! La fenêtre « Exporter » : préréglage, encodeur, fichier de sortie, puis
//! l'export dans son propre fil (`kino-export`), avec sa barre de progression
//! et un bouton pour l'annuler. L'export lit l'instantané du projet pris au
//! départ : on peut continuer à monter pendant ce temps.

use crate::i18n::{self, Lang};
use crate::theme;
use eframe::egui;
use kino_export::{ExportError, ExportRequest, Exported, Preset, Progress, Stage, VideoCodec, PRESETS};
use kino_render::{EffectRegistry, Gpu};
use kino_session::Snapshot;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Un export en cours.
struct Running {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Progress>>>,
    video: bool,
    result: Receiver<Result<Exported, ExportError>>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
    started: Instant,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Fermer Kino pendant un export l'annule : rien de partiel ne reste.
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Fin d'un export, telle qu'affichée.
#[derive(Clone, Debug)]
pub enum Finished {
    Done(Exported),
    Cancelled,
    Failed(String),
}

type Repaint = Arc<Mutex<Option<egui::Context>>>;

pub struct ExportWindow {
    pub open: bool,
    preset: usize,
    /// `None` : le premier encodeur qui marche (matériel d'abord).
    encoder: Option<String>,
    path: String,
    /// Les encodeurs qui marchent, par codec, quand on les connaît (les essayer prend une seconde).
    encoders: HashMap<VideoCodec, Vec<&'static str>>,
    asked: HashMap<VideoCodec, Receiver<Vec<&'static str>>>,
    /// Réponses du dialogue « Choisir… ».
    picked: (Sender<PathBuf>, Receiver<PathBuf>),
    running: Option<Running>,
    finished: Option<Finished>,
    repaint: Repaint,
}

impl Default for ExportWindow {
    fn default() -> ExportWindow {
        ExportWindow {
            open: false,
            preset: 0,
            encoder: None,
            path: String::new(),
            encoders: HashMap::new(),
            asked: HashMap::new(),
            picked: mpsc::channel(),
            running: None,
            finished: None,
            repaint: Arc::default(),
        }
    }
}

/// Dossier proposé quand le projet n'a pas encore de fichier : « Vidéos » de l'utilisateur.
fn default_dir() -> PathBuf {
    let videos = std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Videos"));
    videos.filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir)
}

/// `path` avec l'extension du préréglage (aucune pour une suite d'images : un dossier).
fn with_extension(path: &Path, preset: &Preset) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "export".into());
    let name = if preset.extension.is_empty() { stem } else { format!("{stem}.{}", preset.extension) };
    path.with_file_name(name)
}

impl ExportWindow {
    /// Ouvre la fenêtre ; propose un nom tiré du projet, à côté de son fichier.
    pub fn open_for(&mut self, snapshot: &Snapshot, untitled: &str) {
        self.open = true;
        if self.running.is_none() {
            self.finished = None;
        }
        if self.path.is_empty() {
            let (dir, stem) = match &snapshot.path {
                Some(p) => (
                    p.parent().map(Path::to_path_buf).unwrap_or_else(default_dir),
                    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                ),
                None if snapshot.project.name.is_empty() => (default_dir(), untitled.to_owned()),
                None => (default_dir(), snapshot.project.name.clone()),
            };
            self.path = with_extension(&dir.join(stem), self.current()).to_string_lossy().into_owned();
        }
    }

    pub fn current(&self) -> &'static Preset {
        &PRESETS[self.preset]
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_path(&mut self, path: impl Into<String>) {
        self.path = path.into();
    }

    /// Change de préréglage ; l'extension du fichier suit, l'encodeur repart en automatique.
    pub fn set_preset(&mut self, id: &str) -> bool {
        let Some(index) = PRESETS.iter().position(|p| p.id == id) else { return false };
        if index != self.preset {
            self.preset = index;
            self.encoder = None;
            if !self.path.is_empty() {
                self.path = with_extension(Path::new(&self.path), self.current()).to_string_lossy().into_owned();
            }
        }
        true
    }

    pub fn set_encoder(&mut self, encoder: Option<String>) {
        self.encoder = encoder;
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn finished(&self) -> Option<&Finished> {
        self.finished.as_ref()
    }

    /// Part faite de l'export en cours (0 à 1), toutes étapes comprises.
    pub fn fraction(&self) -> Option<f32> {
        let running = self.running.as_ref()?;
        let progress = *running.progress.lock().ok()?;
        let Some(p) = progress else { return Some(0.0) };
        let part = if p.total == 0 { 0.0 } else { (p.done as f32 / p.total as f32).clamp(0.0, 1.0) };
        Some(match (running.video, p.stage) {
            // Sans images, tout est dans le son.
            (false, _) => part,
            (true, Stage::Sound) => 0.1 * part,
            // `min` : en f32, 0.1 + 0.85 vaut 0.95000005, un cheveu au-dessus
            // de la finition, et la barre reculerait.
            (true, Stage::Pictures) => (0.1 + 0.85 * part).min(0.95),
            (true, Stage::Finishing) => 0.95 + 0.05 * part,
        })
    }

    /// Lance l'export du projet de `snapshot`. Refusé (message) si un export tourne déjà ou si le chemin est vide.
    pub fn start(
        &mut self,
        gpu: Arc<Gpu>,
        effects: Arc<EffectRegistry>,
        snapshot: &Snapshot,
        lang: Lang,
    ) -> Result<(), String> {
        if self.running.is_some() {
            return Err(i18n::text(lang, "export.busy").into());
        }
        let path = PathBuf::from(self.path.trim());
        if path.as_os_str().is_empty() {
            return Err(i18n::text(lang, "export.no_path").into());
        }
        let request = ExportRequest {
            sequence_id: None,
            preset: self.current().id.into(),
            path: path.clone(),
            range: None,
            encoder: self.encoder.clone(),
        };
        let project = Arc::clone(&snapshot.project);
        let cancel: Arc<AtomicBool> = Arc::default();
        let progress: Arc<Mutex<Option<Progress>>> = Arc::default();
        let (tx, result) = mpsc::channel();
        let thread = {
            let (cancel, progress, repaint) = (Arc::clone(&cancel), Arc::clone(&progress), Arc::clone(&self.repaint));
            std::thread::Builder::new()
                .name("kino-export".into())
                .spawn(move || {
                    let mut last = Instant::now();
                    let outcome = kino_export::export(&gpu, &project, &effects, &request, &cancel, &mut |p| {
                        if let Ok(mut slot) = progress.lock() {
                            *slot = Some(p);
                        }
                        // Redessiner dix fois par seconde au plus.
                        if last.elapsed() >= Duration::from_millis(100) {
                            last = Instant::now();
                            wake(&repaint);
                        }
                    });
                    let _ = tx.send(outcome);
                    wake(&repaint);
                })
                .map_err(|e| e.to_string())?
        };
        tracing::info!("export {} vers {}", self.current().id, path.display());
        self.finished = None;
        self.running = Some(Running {
            cancel,
            progress,
            video: self.current().video.is_some(),
            result,
            thread: Some(thread),
            path,
            started: Instant::now(),
        });
        Ok(())
    }

    /// Demande l'arrêt de l'export en cours (il se termine au plus vite, sans rien laisser).
    pub fn cancel(&self) {
        if let Some(running) = &self.running {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Lit la fin de l'export ; renvoie le message pour la barre d'état quand il vient de finir.
    pub fn poll(&mut self, lang: Lang) -> Option<String> {
        let running = self.running.as_ref()?;
        let outcome = running.result.try_recv().ok()?;
        let mut running = self.running.take()?;
        if let Some(thread) = running.thread.take() {
            let _ = thread.join();
        }
        let t = |key| i18n::text(lang, key);
        let (finished, message) = match outcome {
            Ok(done) => {
                tracing::info!("export fini en {:.1} s : {}", done.seconds, done.path.display());
                let message = format!("{} {} ({:.1} s)", t("export.done"), done.path.display(), done.seconds);
                (Finished::Done(done), message)
            }
            Err(ExportError::Cancelled) => (Finished::Cancelled, t("export.cancelled").to_owned()),
            Err(e) => {
                tracing::warn!("export de {} : {e}", running.path.display());
                (Finished::Failed(e.to_string()), e.to_string())
            }
        };
        self.finished = Some(finished);
        Some(message)
    }

    /// Attend la fin de l'export (tests) ; renvoie le message de fin.
    pub fn wait(&mut self, lang: Lang, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(message) = self.poll(lang) {
                return Some(message);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// Les encodeurs du codec qui marchent ici ; essayés une fois, en fond.
    fn encoders(&mut self, codec: VideoCodec) -> Option<&[&'static str]> {
        if let Some(rx) = self.asked.get(&codec) {
            if let Ok(found) = rx.try_recv() {
                self.encoders.insert(codec, found);
                self.asked.remove(&codec);
            }
        } else if !self.encoders.contains_key(&codec) {
            let (tx, rx) = mpsc::channel();
            let repaint = Arc::clone(&self.repaint);
            let _ = std::thread::Builder::new().name("kino-encodeurs".into()).spawn(move || {
                let _ = tx.send(kino_export::usable_encoders(codec));
                wake(&repaint);
            });
            self.asked.insert(codec, rx);
        }
        self.encoders.get(&codec).map(Vec::as_slice)
    }

    fn pick_path(&self, lang: Lang) {
        let tx = self.picked.0.clone();
        let repaint = Arc::clone(&self.repaint);
        let current = PathBuf::from(&self.path);
        let preset = self.current();
        let _ = std::thread::Builder::new().name("kino-dialogue".into()).spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(i18n::text(lang, "export.choose"));
            if let Some(dir) = current.parent().filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            if let Some(name) = current.file_name() {
                dialog = dialog.set_file_name(name.to_string_lossy());
            }
            let picked = if preset.extension.is_empty() {
                dialog.pick_folder()
            } else {
                dialog.add_filter(preset.name, &[preset.extension]).save_file()
            };
            if let Some(path) = picked {
                let _ = tx.send(path);
            }
            wake(&repaint);
        });
    }

    /// Une image de la fenêtre. Renvoie un message pour la barre d'état (refus, fin d'export).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        snapshot: &Snapshot,
        gpu: &Arc<Gpu>,
        effects: &Arc<EffectRegistry>,
    ) -> Option<String> {
        if let Ok(mut repaint) = self.repaint.lock() {
            repaint.get_or_insert_with(|| ctx.clone());
        }
        while let Ok(path) = self.picked.1.try_recv() {
            self.path = path.to_string_lossy().into_owned();
        }
        let mut message = self.poll(lang);
        if !self.open {
            return message;
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        let running = self.running.is_some();
        egui::Window::new(t("export.title"))
            .id(egui::Id::unique("fenetre-export"))
            .open(&mut open)
            .default_width(460.0)
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(ctx.content_rect().center_top() + egui::vec2(0.0, 80.0))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!running, |ui| {
                    egui::Grid::new("export-reglages").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        let label = ui.label(t("export.preset"));
                        let mut chosen = None;
                        let combo = egui::ComboBox::from_id_salt("export-prereglage")
                            .width(300.0)
                            .selected_text(self.current().name)
                            .show_ui(ui, |ui| {
                                for preset in PRESETS {
                                    let selected = preset.id == self.current().id;
                                    if ui.selectable_label(selected, preset.name).clicked() {
                                        chosen = Some(preset.id);
                                    }
                                }
                            });
                        combo.response.labelled_by(label.id);
                        if let Some(id) = chosen {
                            self.set_preset(id);
                        }
                        ui.end_row();

                        ui.label("");
                        ui.add(egui::Label::new(egui::RichText::new(self.current().description).weak()).wrap());
                        ui.end_row();

                        if let Some(codec) = self.current().video.filter(|c| *c != VideoCodec::Png) {
                            let label = ui.label(t("export.encoder"));
                            let encoders = self.encoders(codec).map(<[_]>::to_vec);
                            let shown = self.encoder.clone().unwrap_or_else(|| t("export.encoder_auto").into());
                            let mut pick = None;
                            let combo = egui::ComboBox::from_id_salt("export-encodeur")
                                .width(300.0)
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(self.encoder.is_none(), t("export.encoder_auto")).clicked() {
                                        pick = Some(None);
                                    }
                                    match &encoders {
                                        Some(list) => {
                                            for name in list {
                                                let on = self.encoder.as_deref() == Some(*name);
                                                if ui.selectable_label(on, *name).clicked() {
                                                    pick = Some(Some(name.to_string()));
                                                }
                                            }
                                        }
                                        None => {
                                            ui.label(egui::RichText::new(t("export.encoder_testing")).weak());
                                        }
                                    }
                                });
                            combo.response.labelled_by(label.id);
                            if let Some(pick) = pick {
                                self.encoder = pick;
                            }
                            ui.end_row();
                        }

                        let label = ui.label(t("export.file"));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(300.0))
                                .labelled_by(label.id);
                            if ui.button(t("export.choose")).clicked() {
                                self.pick_path(lang);
                            }
                        });
                        ui.end_row();
                    });
                    let target = Path::new(self.path.trim());
                    if !self.path.trim().is_empty() && target.exists() {
                        ui.colored_label(theme::ACCENT, t("export.replace"));
                    }
                });
                ui.add_space(8.0);
                if let Some(fraction) = self.fraction() {
                    let elapsed = self.running.as_ref().map_or(0.0, |r| r.started.elapsed().as_secs_f32());
                    ui.add(egui::ProgressBar::new(fraction).show_percentage().text(format!(
                        "{:.0} % · {:.0} s",
                        fraction * 100.0,
                        elapsed
                    )));
                }
                match &self.finished {
                    Some(Finished::Done(done)) => {
                        let mut text = format!("{} {}", t("export.done"), done.path.display());
                        if !done.warnings.is_empty() {
                            text += &format!(" ({} {})", done.warnings.len(), t("export.warnings"));
                        }
                        ui.label(text).on_hover_text(done.warnings.join("\n"));
                    }
                    Some(Finished::Cancelled) => {
                        ui.label(t("export.cancelled"));
                    }
                    Some(Finished::Failed(e)) => {
                        ui.colored_label(theme::ACCENT, e);
                    }
                    None => {}
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if running {
                        if ui.button(t("export.cancel")).clicked() {
                            self.cancel();
                        }
                    } else {
                        let empty = snapshot.project.main().duration() == kino_core::Time::ZERO;
                        let start = ui.add_enabled(!empty, egui::Button::new(t("export.start")));
                        if start.clicked() {
                            if let Err(e) = self.start(Arc::clone(gpu), Arc::clone(effects), snapshot, lang) {
                                message = Some(e);
                            }
                        }
                    }
                    if let Some(Finished::Done(done)) = &self.finished {
                        if ui.button(t("export.reveal")).clicked() {
                            reveal(&done.path);
                        }
                    }
                });
            });
        self.open = open;
        if self.running.is_some() {
            // La barre avance même sans nouvelle du fil (le temps écoulé).
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        message
    }
}

fn wake(repaint: &Repaint) {
    if let Some(ctx) = repaint.lock().ok().and_then(|c| c.clone()) {
        ctx.request_repaint();
    }
}

/// Montre le fichier dans l'Explorateur (ou le dossier, ailleurs).
fn reveal(path: &Path) {
    #[cfg(windows)]
    let launched = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    #[cfg(not(windows))]
    let launched = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
    if let Err(e) = launched {
        tracing::warn!("impossible de montrer {} : {e}", path.display());
    }
}
