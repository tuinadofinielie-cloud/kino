//! Fenêtre « Supprimer l'arrière-plan » (Édition → Supprimer l'arrière-plan…) : le clip vidéo choisi seul passe,
//! image par image, par le détoureur des réglages de l'IA (dans un fil, avec progression et arrêt) ; le résultat
//! est un seul lot de commandes (vidéo de cache sur une piste au-dessus, clip en cache luma). C'est le même calcul
//! que l'outil MCP `remove_background`.

use crate::i18n::{self, Lang};
use eframe::egui::{self, RichText};
use kino_ai::Ai;
use kino_core::{Command, Id, MediaKind, Source, TrackKind};
use kino_session::Snapshot;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

struct Job {
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    done: Receiver<Result<Vec<Command>, String>>,
}

#[derive(Default)]
pub struct BackgroundWindow {
    pub open: bool,
    job: Option<Job>,
    message: Option<String>,
}

/// Le clip vidéo (d'une vidéo) choisi seul dans la séquence principale.
fn chosen(snapshot: &Snapshot, selection: &BTreeSet<Id>) -> Option<Id> {
    let p = &snapshot.project;
    let mut found = p
        .main()
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter(|c| selection.contains(&c.id));
    let clip = found.next()?;
    if found.next().is_some() || selection.len() != 1 {
        return None;
    }
    let Source::Media(m) = clip.source else { return None };
    (p.media(m)?.kind == MediaKind::Video).then_some(clip.id)
}

impl BackgroundWindow {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    fn start(&mut self, ai: Ai, snapshot: &Snapshot, clip_id: Id) {
        let project = Arc::clone(&snapshot.project);
        let (cancel, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (c, p) = (Arc::clone(&cancel), Arc::clone(&progress));
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("kino-detourage".into()).spawn(move || {
            let result = kino_agent::background::remove_background(&ai, &project, clip_id, &c, &mut |f| {
                p.store(f.to_bits(), Ordering::Relaxed)
            });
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
            Err(mpsc::TryRecvError::Disconnected) => Err("le fil du détourage s'est arrêté".into()),
        };
        self.job = None;
        match result {
            Ok(commands) => {
                self.message = Some(i18n::text(lang, "background.done").to_owned());
                Some(commands)
            }
            Err(e) => {
                self.message = Some(e);
                None
            }
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
        ai: &Ai,
    ) -> Option<Vec<Command>> {
        let out = self.poll(lang);
        if !self.open {
            return out;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        egui::Window::new(t("background.title"))
            .id(egui::Id::unique("fenetre-detourage"))
            .open(&mut open)
            .default_width(380.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(RichText::new(t("background.help")).weak());
                match (&self.job, chosen(snapshot, selection), ai.segmenter()) {
                    (Some(job), _, _) => {
                        ui.horizontal(|ui| {
                            let done = f32::from_bits(job.progress.load(Ordering::Relaxed));
                            ui.add(egui::ProgressBar::new(done).desired_width(160.0).show_percentage());
                            if ui.button(t("background.stop")).clicked() {
                                job.cancel.store(true, Ordering::Relaxed);
                            }
                        });
                    }
                    (None, None, _) => {
                        ui.label(t("background.choose"));
                    }
                    (None, Some(_), Err(why)) => {
                        ui.add(egui::Label::new(RichText::new(why).weak()).wrap());
                    }
                    (None, Some(clip), Ok(_)) => {
                        if ui.button(t("background.run")).clicked() {
                            self.start(ai.clone(), snapshot, clip);
                        }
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
