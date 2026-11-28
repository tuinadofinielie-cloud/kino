//! Fenêtre « Supprimer les silences » (Édition → Supprimer les silences…) : repère les silences de la séquence
//! principale dans ce qu'on entend (seuil, durée minimale, marge), les montre, puis les retire de toutes les
//! pistes en un seul Ctrl+Z. Le repérage tourne dans son propre fil. C'est le même calcul que les outils MCP
//! `detect_silences` et `remove_silences`.

use crate::i18n::{self, Lang};
use eframe::egui;
use kino_analysis::silence::SilenceOptions;
use kino_core::{Command, Id, Project, Time, TimeRange};
use kino_session::Snapshot;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

type Detected = Result<(Vec<TimeRange>, Vec<String>), String>;

struct Job {
    done: Receiver<Detected>,
    sequence_id: Id,
    revision: u64,
}

/// Les silences trouvés, valables tant que le projet n'a pas changé.
struct Found {
    sequence_id: Id,
    revision: u64,
    ranges: Vec<TimeRange>,
}

pub struct SilencesWindow {
    pub open: bool,
    threshold_db: f64,
    min_duration: f64,
    padding: f64,
    job: Option<Job>,
    found: Option<Found>,
    message: Option<String>,
}

impl Default for SilencesWindow {
    fn default() -> SilencesWindow {
        let o = SilenceOptions::default();
        SilencesWindow {
            open: false,
            threshold_db: o.threshold_db,
            min_duration: o.min_duration.as_secs(),
            padding: o.padding.as_secs(),
            job: None,
            found: None,
            message: None,
        }
    }
}

impl SilencesWindow {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Le nombre de silences trouvés et pas encore retirés.
    pub fn found(&self) -> usize {
        self.found.as_ref().map_or(0, |f| f.ranges.len())
    }

    fn options(&self) -> SilenceOptions {
        SilenceOptions {
            threshold_db: self.threshold_db,
            min_duration: Time::from_secs(self.min_duration),
            padding: Time::from_secs(self.padding),
        }
    }

    /// Lance le repérage sur la séquence principale.
    pub fn start(&mut self, project: Arc<Project>, revision: u64) {
        let options = self.options();
        let sequence_id = project.main().id;
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("kino-silences".into()).spawn(move || {
            let _ = tx.send(kino_agent::silences::detect(&project, sequence_id, options));
        });
        match spawned {
            Ok(_) => {
                self.message = None;
                self.found = None;
                self.job = Some(Job { done: rx, sequence_id, revision });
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
            Ok((ranges, warnings)) => {
                let total: f64 = ranges.iter().map(|r| (r.end - r.start).as_secs()).sum();
                let mut message = if ranges.is_empty() {
                    t("silences.none").to_owned()
                } else {
                    format!("{} {} ({total:.1} s)", ranges.len(), t("silences.found"))
                };
                for w in warnings {
                    message.push_str(&format!(" ; {w}"));
                }
                self.message = Some(message);
                self.found = Some(Found { sequence_id: job.sequence_id, revision: job.revision, ranges });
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
        egui::Window::new(t("silences.title"))
            .id(egui::Id::unique("fenetre-silences"))
            .open(&mut open)
            .default_width(380.0)
            .collapsible(false)
            .show(ctx, |ui| out = self.contents(ui, lang, snapshot));
        self.open = open;
        out
    }

    fn contents(&mut self, ui: &mut egui::Ui, lang: Lang, snapshot: &Snapshot) -> Option<Vec<Command>> {
        let t = |key| i18n::text(lang, key);
        ui.label(egui::RichText::new(t("silences.help")).weak());
        egui::Grid::new("silences-reglages").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            let fields: [(&str, &mut f64, std::ops::RangeInclusive<f64>, &str); 3] = [
                ("silences.threshold", &mut self.threshold_db, -90.0..=-10.0, " dB"),
                ("silences.min_duration", &mut self.min_duration, 0.1..=10.0, " s"),
                ("silences.padding", &mut self.padding, 0.0..=1.0, " s"),
            ];
            for (key, value, range, suffix) in fields {
                let label = ui.label(t(key));
                ui.add(egui::DragValue::new(value).range(range).speed(0.05).suffix(suffix).max_decimals(2))
                    .labelled_by(label.id);
                ui.end_row();
            }
        });
        let valid = self.padding * 2.0 < self.min_duration;
        if !valid {
            ui.label(egui::RichText::new(t("silences.padding_too_big")).color(crate::theme::MISSING));
        }
        let mut out = None;
        ui.horizontal(|ui| {
            let idle = self.job.is_none();
            if ui.add_enabled(idle && valid, egui::Button::new(t("silences.detect"))).clicked() {
                self.start(Arc::clone(&snapshot.project), snapshot.revision);
            }
            if !idle {
                ui.spinner();
            }
            let current = self.found.as_ref().filter(|f| f.revision == snapshot.revision && !f.ranges.is_empty());
            if ui.add_enabled(current.is_some(), egui::Button::new(t("silences.remove"))).clicked() {
                if let Some(found) = self.found.take() {
                    out = Some(vec![Command::RemoveRanges {
                        sequence_id: Some(found.sequence_id),
                        ranges: found.ranges,
                    }]);
                    self.message = Some(t("silences.removed").to_owned());
                }
            }
        });
        if let Some(found) = &self.found {
            if found.revision != snapshot.revision {
                ui.label(egui::RichText::new(t("silences.stale")).weak());
            }
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                for r in &found.ranges {
                    ui.label(format!("{:.2} s à {:.2} s", r.start.as_secs(), r.end.as_secs()));
                }
            });
        }
        if let Some(message) = &self.message {
            ui.label(message);
        }
        out
    }
}
