//! Fenêtre « Suivre un point » (Affichage → Suivre un point…) : le clip vidéo
//! choisi, un point en pixels de la séquence (par défaut le centre du clip à
//! l'écran), de la tête de lecture à la fin du clip (ou à rebours jusqu'à son
//! début), et où poser le résultat : rien, la stabilisation du clip, un autre
//! clip qui suit le point, ou un masque. Le suivi tourne dans son propre fil,
//! avec sa progression et un bouton pour l'arrêter ; une fois fini, il devient
//! un lot de commandes (un seul Ctrl+Z). C'est le même calcul que l'outil MCP
//! `track_point`.

use crate::i18n::{self, Lang};
use crate::timeline_ui::clip_name;
use eframe::egui;
use kino_analysis::{Target, Track, TrackRequest, TrackerOptions};
use kino_core::{Clip, Command, Id, MediaKind, Point, Project, Source, Time, TrackKind};
use kino_session::Snapshot;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

/// Où poser le suivi, tel que la fenêtre le propose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    Nothing,
    Stabilize,
    Clip(Id),
    Mask(Id),
}

struct Job {
    cancel: Arc<AtomicBool>,
    /// Avancement, bits d'un f32 de 0 à 1.
    progress: Arc<AtomicU32>,
    done: Receiver<Result<Track, String>>,
    project: Arc<Project>,
    apply: Apply,
}

pub struct TrackWindow {
    pub open: bool,
    clip: Option<Id>,
    point: Point,
    backward: bool,
    apply: Apply,
    patch: usize,
    search: usize,
    job: Option<Job>,
    /// Ce qu'a donné le dernier suivi (ou pourquoi il a échoué).
    message: Option<String>,
}

impl Default for TrackWindow {
    fn default() -> TrackWindow {
        TrackWindow {
            open: false,
            clip: None,
            point: Point { x: 0.0, y: 0.0 },
            backward: false,
            apply: Apply::Nothing,
            patch: TrackerOptions::default().patch,
            search: TrackerOptions::default().search,
            job: None,
            message: None,
        }
    }
}

/// Le clip vidéo (lu dans un fichier vidéo) choisi seul dans la timeline.
fn chosen<'a>(project: &'a Project, selection: &BTreeSet<Id>) -> Option<&'a Clip> {
    let seq = project.main();
    let mut found = seq
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter(|c| selection.contains(&c.id))
        .filter(
            |c| matches!(c.source, Source::Media(m) if project.media(m).is_some_and(|m| m.kind == MediaKind::Video)),
        );
    let clip = found.next()?;
    found.next().is_none().then_some(clip)
}

impl TrackWindow {
    /// Un suivi tourne.
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Le dernier message (résultat ou erreur).
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Choisit le point (pixels de la séquence) et la cible ; pour les tests et la palette.
    pub fn set(&mut self, point: Point, apply: Apply) {
        self.point = point;
        self.apply = apply;
    }

    /// Lance le suivi du clip `clip` depuis `at`.
    pub fn start(&mut self, project: Arc<Project>, clip: &Clip, at: Time) {
        let until = if self.backward { clip.start } else { clip.end() };
        let req = TrackRequest {
            clip_id: clip.id,
            at,
            point: self.point,
            until,
            options: TrackerOptions { patch: self.patch, search: self.search, min_score: 0.5 },
        };
        let (cancel, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (tx, rx) = mpsc::channel();
        let job_project = Arc::clone(&project);
        let (c, p) = (Arc::clone(&cancel), Arc::clone(&progress));
        let spawned = std::thread::Builder::new().name("kino-suivi".into()).spawn(move || {
            let result =
                kino_analysis::track_clip(&job_project, &req, &c, &mut |f| p.store(f.to_bits(), Ordering::Relaxed));
            let _ = tx.send(result);
        });
        if let Err(e) = spawned {
            self.message = Some(e.to_string());
            return;
        }
        self.message = None;
        self.job = Some(Job { cancel, progress, done: rx, project, apply: self.apply });
    }

    /// Le suivi fini : les commandes à appliquer, et le message.
    fn finish(&mut self, lang: Lang) -> Option<Vec<Command>> {
        let job = self.job.as_ref()?;
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("le fil du suivi s'est arrêté".into()),
        };
        let job = self.job.take().expect("vu juste avant");
        let t = |key| i18n::text(lang, key);
        let track = match result {
            Ok(track) => track,
            Err(e) => {
                self.message = Some(e);
                return None;
            }
        };
        let mut message = format!("{} {}", track.samples.len(), t("track.frames"));
        if let Some(at) = track.lost_at {
            message.push_str(&format!(" ; {} {:.2} s", t("track.lost"), at.as_secs()));
        }
        if track.cancelled {
            message.push_str(&format!(" ; {}", t("track.stopped")));
        }
        let target = match job.apply {
            Apply::Nothing => None,
            Apply::Stabilize => Some(Target::Stabilize),
            Apply::Clip(id) => Some(Target::Clip(id)),
            Apply::Mask(mask_id) => Some(Target::Mask { clip_id: track.clip_id, mask_id }),
        };
        let commands = match target.map(|target| kino_analysis::apply(&job.project, &track, target)) {
            None => None,
            Some(Ok(commands)) => Some(commands),
            Some(Err(e)) => {
                message.push_str(&format!(" ; {e}"));
                None
            }
        };
        self.message = Some(message);
        commands
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
        playhead: Time,
    ) -> Option<Vec<Command>> {
        let out = self.finish(lang);
        if !self.open {
            return out;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        egui::Window::new(t("track.title"))
            .id(egui::Id::unique("fenetre-suivi"))
            .open(&mut open)
            .default_width(380.0)
            .collapsible(false)
            .show(ctx, |ui| self.contents(ui, lang, snapshot, selection, playhead));
        self.open = open;
        out
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
        playhead: Time,
    ) {
        let t = |key| i18n::text(lang, key);
        let project = &snapshot.project;
        let Some(clip) = chosen(project, selection) else {
            ui.label(t("track.no_clip"));
            self.clip = None;
            return;
        };
        let seq = &project.main().settings;
        let size = (seq.width as f64, seq.height as f64);
        if self.clip != Some(clip.id) {
            // Un autre clip : le point repart de son centre à l'écran, rien n'est posé.
            self.clip = Some(clip.id);
            let local = playhead.clamp(clip.start, clip.end()) - clip.start;
            self.point = kino_analysis::geometry::layer_to_sequence(clip, local, Point { x: 0.0, y: 0.0 }, size);
            self.apply = Apply::Nothing;
        }
        let running = self.job.is_some();
        ui.add_enabled_ui(!running, |ui| {
            egui::Grid::new("suivi-reglages").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(t("track.point"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.point.x).prefix("x ").range(0.0..=size.0));
                    ui.add(egui::DragValue::new(&mut self.point.y).prefix("y ").range(0.0..=size.1));
                });
                ui.end_row();
                ui.label(t("track.direction"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.backward, false, t("track.forward"));
                    ui.radio_value(&mut self.backward, true, t("track.backward"));
                });
                ui.end_row();
                let label = ui.label(t("track.apply")).id;
                let name = |a: Apply| match a {
                    Apply::Nothing => t("track.apply_nothing").to_string(),
                    Apply::Stabilize => t("track.apply_stabilize").to_string(),
                    Apply::Clip(id) => {
                        let name = project.clip(id).map_or(id.to_string(), |c| clip_name(project, c, lang));
                        format!("{} {name}", t("track.apply_clip"))
                    }
                    Apply::Mask(id) => {
                        let n = clip.masks.iter().position(|m| m.id == id).map_or(0, |n| n + 1);
                        format!("{} {n}", t("track.apply_mask"))
                    }
                };
                // Les autres clips vidéo à l'écran pendant ce clip, et ses masques.
                let mut choices = vec![Apply::Nothing, Apply::Stabilize];
                for track in project.main().tracks.iter().filter(|t| t.kind == TrackKind::Video) {
                    for other in track.clips.iter().filter(|c| c.id != clip.id) {
                        if other.start < clip.end() && other.end() > clip.start {
                            choices.push(Apply::Clip(other.id));
                        }
                    }
                }
                choices.extend(clip.masks.iter().map(|m| Apply::Mask(m.id)));
                if !choices.contains(&self.apply) {
                    self.apply = Apply::Nothing;
                }
                egui::ComboBox::from_id_salt("suivi-cible")
                    .selected_text(name(self.apply))
                    .show_ui(ui, |ui| {
                        for choice in choices {
                            ui.selectable_value(&mut self.apply, choice, name(choice));
                        }
                    })
                    .response
                    .labelled_by(label);
                ui.end_row();
                ui.label(t("track.patch")).on_hover_text(t("track.patch_hint"));
                ui.add(egui::DragValue::new(&mut self.patch).range(2..=100).suffix(" px"));
                ui.end_row();
                ui.label(t("track.search")).on_hover_text(t("track.search_hint"));
                ui.add(egui::DragValue::new(&mut self.search).range(1..=200).suffix(" px"));
                ui.end_row();
            });
        });
        ui.label(egui::RichText::new(t("track.hint")).weak().small());
        ui.add_space(6.0);
        if let Some(job) = &self.job {
            let progress = f32::from_bits(job.progress.load(Ordering::Relaxed));
            ui.add(egui::ProgressBar::new(progress).show_percentage());
            if ui.button(t("track.stop")).clicked() {
                job.cancel.store(true, Ordering::Relaxed);
            }
        } else if ui.button(t("track.run")).clicked() {
            let at = playhead.clamp(clip.start, clip.end() - project.main().settings.fps.frames_to_time(1));
            self.start(Arc::clone(project), clip, at);
        }
        if let Some(message) = &self.message {
            ui.label(message);
        }
    }
}
