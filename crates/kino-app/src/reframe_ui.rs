//! Fenêtre « Recadrer » (Édition → Recadrer en vertical…) : une nouvelle séquence au format choisi (9:16, 4:5,
//! 1:1) qui montre la séquence principale en suivant son sujet. L'analyse tourne dans un fil (progression, arrêt) ;
//! le résultat est un seul lot de commandes (un seul Ctrl+Z). C'est le même calcul que l'outil MCP
//! `reframe_sequence`.

use crate::i18n::{self, Lang};
use eframe::egui;
use kino_analysis::reframe::{reframe_commands, subject_track, ReframeOptions};
use kino_core::{Command, Project};
use kino_session::Snapshot;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

const ASPECTS: [(u32, u32); 3] = [(9, 16), (4, 5), (1, 1)];

struct Job {
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    done: Receiver<Result<Vec<Command>, String>>,
}

pub struct ReframeWindow {
    pub open: bool,
    aspect: (u32, u32),
    job: Option<Job>,
    message: Option<String>,
}

impl Default for ReframeWindow {
    fn default() -> ReframeWindow {
        ReframeWindow { open: false, aspect: ASPECTS[0], job: None, message: None }
    }
}

impl ReframeWindow {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn start(&mut self, project: Arc<Project>) {
        let options = ReframeOptions { aspect: self.aspect, ..ReframeOptions::default() };
        let (cancel, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (c, p) = (Arc::clone(&cancel), Arc::clone(&progress));
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("kino-recadrage".into()).spawn(move || {
            let main = project.main().id;
            let result = subject_track(&project, main, options, &c, &mut |f| p.store(f.to_bits(), Ordering::Relaxed))
                .and_then(|samples| reframe_commands(&project, main, &samples, options))
                .map(|(commands, _)| commands);
            let _ = tx.send(result);
        });
        match spawned {
            Ok(_) => {
                self.message = None;
                self.job = Some(Job { cancel, progress, done: rx });
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    fn poll(&mut self, lang: Lang) -> Option<Vec<Command>> {
        let job = self.job.as_ref()?;
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("le fil du recadrage s'est arrêté".into()),
        };
        self.job = None;
        match result {
            Ok(commands) => {
                self.message = Some(i18n::text(lang, "reframe.done").to_owned());
                Some(commands)
            }
            Err(e) => {
                self.message = Some(e);
                None
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, snapshot: &Snapshot) -> Option<Vec<Command>> {
        let out = self.poll(lang);
        if !self.open {
            return out;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        egui::Window::new(t("reframe.title"))
            .id(egui::Id::unique("fenetre-recadrage"))
            .open(&mut open)
            .default_width(360.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(t("reframe.help")).weak());
                ui.horizontal(|ui| {
                    ui.label(t("reframe.aspect"));
                    for a in ASPECTS {
                        ui.selectable_value(&mut self.aspect, a, format!("{}:{}", a.0, a.1));
                    }
                });
                match &self.job {
                    None => {
                        if ui.button(t("reframe.run")).clicked() {
                            self.start(Arc::clone(&snapshot.project));
                        }
                    }
                    Some(job) => {
                        ui.horizontal(|ui| {
                            let done = f32::from_bits(job.progress.load(Ordering::Relaxed));
                            ui.add(egui::ProgressBar::new(done).desired_width(160.0).show_percentage());
                            if ui.button(t("reframe.stop")).clicked() {
                                job.cancel.store(true, Ordering::Relaxed);
                            }
                        });
                    }
                }
                if let Some(m) = &self.message {
                    ui.label(m);
                }
            });
        self.open = open;
        out
    }
}
