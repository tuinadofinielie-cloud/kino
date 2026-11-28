//! Fenêtre « Repérer les plans » (Édition → Repérer les plans…) : les changements de plan des vidéos de la
//! séquence principale, trouvés dans un fil (progression, arrêt), puis coupés ou marqués d'un repère en un seul
//! Ctrl+Z. C'est le même calcul que les outils MCP `detect_scene_cuts` et `split_at_scene_cuts`.

use crate::i18n::{self, Lang};
use eframe::egui;
use kino_analysis::scene::{cut_commands, sequence_cuts, Cut, SceneOptions};
use kino_core::{Command, Id, Project, Time};
use kino_session::Snapshot;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

struct Job {
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    done: Receiver<Result<Vec<Cut>, String>>,
    sequence_id: Id,
    revision: u64,
}

struct Found {
    sequence_id: Id,
    revision: u64,
    cuts: Vec<Cut>,
}

pub struct ScenesWindow {
    pub open: bool,
    threshold: f32,
    min_shot: f64,
    job: Option<Job>,
    found: Option<Found>,
    message: Option<String>,
}

impl Default for ScenesWindow {
    fn default() -> ScenesWindow {
        let o = SceneOptions::default();
        ScenesWindow {
            open: false,
            threshold: o.threshold,
            min_shot: o.min_shot.as_secs(),
            job: None,
            found: None,
            message: None,
        }
    }
}

impl ScenesWindow {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Le nombre de coupes trouvées et pas encore posées.
    pub fn found(&self) -> usize {
        self.found.as_ref().map_or(0, |f| f.cuts.len())
    }

    pub fn start(&mut self, project: Arc<Project>, revision: u64) {
        let options = SceneOptions { threshold: self.threshold, min_shot: Time::from_secs(self.min_shot) };
        let sequence_id = project.main().id;
        let (cancel, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (c, p) = (Arc::clone(&cancel), Arc::clone(&progress));
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("kino-plans".into()).spawn(move || {
            let result =
                sequence_cuts(&project, sequence_id, options, &c, &mut |f| p.store(f.to_bits(), Ordering::Relaxed));
            let _ = tx.send(result);
        });
        match spawned {
            Ok(_) => {
                self.message = None;
                self.found = None;
                self.job = Some(Job { cancel, progress, done: rx, sequence_id, revision });
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    fn poll(&mut self, lang: Lang) {
        let Some(job) = &self.job else { return };
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("le fil du repérage s'est arrêté".into()),
        };
        let job = self.job.take().expect("vu juste avant");
        let t = |key| i18n::text(lang, key);
        match result {
            Ok(cuts) => {
                let mut message = if cuts.is_empty() {
                    t("scenes.none").to_owned()
                } else {
                    format!("{} {}", cuts.len(), t("scenes.found"))
                };
                if job.cancel.load(Ordering::Relaxed) {
                    message.push_str(&format!(" ; {}", t("scenes.stopped")));
                }
                self.message = Some(message);
                self.found = Some(Found { sequence_id: job.sequence_id, revision: job.revision, cuts });
            }
            Err(e) => self.message = Some(e),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, snapshot: &Snapshot) -> Option<Vec<Command>> {
        self.poll(lang);
        if !self.open {
            return None;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        let mut out = None;
        egui::Window::new(t("scenes.title"))
            .id(egui::Id::unique("fenetre-plans"))
            .open(&mut open)
            .default_width(380.0)
            .collapsible(false)
            .show(ctx, |ui| out = self.contents(ui, lang, snapshot));
        self.open = open;
        out
    }

    fn contents(&mut self, ui: &mut egui::Ui, lang: Lang, snapshot: &Snapshot) -> Option<Vec<Command>> {
        let t = |key| i18n::text(lang, key);
        ui.label(egui::RichText::new(t("scenes.help")).weak());
        egui::Grid::new("plans-reglages").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            let label = ui.label(t("scenes.threshold"));
            ui.add(egui::DragValue::new(&mut self.threshold).range(0.05..=1.0).speed(0.01).max_decimals(2))
                .labelled_by(label.id);
            ui.end_row();
            let label = ui.label(t("scenes.min_shot"));
            ui.add(
                egui::DragValue::new(&mut self.min_shot).range(0.04..=60.0).speed(0.05).suffix(" s").max_decimals(2),
            )
            .labelled_by(label.id);
            ui.end_row();
        });
        let mut out = None;
        ui.horizontal(|ui| match &self.job {
            None => {
                if ui.button(t("scenes.detect")).clicked() {
                    self.start(Arc::clone(&snapshot.project), snapshot.revision);
                }
            }
            Some(job) => {
                let done = f32::from_bits(job.progress.load(Ordering::Relaxed));
                ui.add(egui::ProgressBar::new(done).desired_width(160.0).show_percentage());
                if ui.button(t("scenes.stop")).clicked() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            }
        });
        let current = self.found.as_ref().is_some_and(|f| f.revision == snapshot.revision && !f.cuts.is_empty());
        ui.horizontal(|ui| {
            for (key, markers) in [("scenes.split", false), ("scenes.markers", true)] {
                if ui.add_enabled(current, egui::Button::new(t(key))).clicked() {
                    if let Some(found) = self.found.take() {
                        out = Some(cut_commands(found.sequence_id, &found.cuts, markers));
                        self.message = Some(t("scenes.done").to_owned());
                    }
                }
            }
        });
        if let Some(found) = &self.found {
            if found.revision != snapshot.revision {
                ui.label(egui::RichText::new(t("scenes.stale")).weak());
            }
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                for c in &found.cuts {
                    ui.label(format!("{:.2} s ({:.2})", c.time.as_secs(), c.score));
                }
            });
        }
        if let Some(message) = &self.message {
            ui.label(message);
        }
        out
    }
}
