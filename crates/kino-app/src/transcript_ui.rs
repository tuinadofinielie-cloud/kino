//! Fenêtre « Transcription » (Affichage → Transcription…) : le montage par le texte.
//!
//! Pour le clip choisi seul dans la timeline (une vidéo avec son, ou un son) : « Transcrire » s'il n'y a pas encore
//! de transcription (dans un fil, avec le transcripteur des réglages de l'IA) ; sinon le texte, mot par mot. Un clic
//! sur un mot y place la tête de lecture et le choisit ; Maj+clic étend le choix. « Supprimer les mots choisis »
//! les retire du montage, image et son ensemble (`RemoveRanges`) ; « Sous-titres automatiques » pose les répliques.
//! Chaque geste est un seul Ctrl+Z. Ce sont les mêmes calculs que les outils MCP `transcribe_media`,
//! `delete_transcript_words` et `subtitles_from_transcript`.

use crate::i18n::{self, Lang};
use eframe::egui::{self, RichText};
use kino_ai::Ai;
use kino_core::transcript::{clip_cues, exact_mapping, source_to_sequence, word_ranges, WordRef};
use kino_core::{Clip, Command, Id, MediaKind, Project, Source, Time};
use kino_session::Snapshot;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

/// Ce que la fenêtre demande à l'application.
pub enum Asked {
    Commands(Vec<Command>),
    Seek(Time),
}

struct Job {
    cancel: Arc<AtomicBool>,
    done: Receiver<Result<Command, String>>,
}

#[derive(Default)]
pub struct TranscriptWindow {
    pub open: bool,
    job: Option<Job>,
    /// Mots choisis, et le clip à qui ils appartiennent.
    picked: BTreeSet<WordRef>,
    anchor: Option<WordRef>,
    clip: Option<Id>,
    message: Option<String>,
}

/// Le clip (lu dans un média avec du son) choisi seul dans la timeline.
fn chosen<'a>(project: &'a Project, selection: &BTreeSet<Id>) -> Option<&'a Clip> {
    let mut found = project.main().tracks.iter().flat_map(|t| &t.clips).filter(|c| selection.contains(&c.id));
    let clip = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let Source::Media(m) = clip.source else { return None };
    let media = project.media(m)?;
    (media.kind != MediaKind::Image && media.has_audio != Some(false)).then_some(clip)
}

impl TranscriptWindow {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn picked(&self) -> usize {
        self.picked.len()
    }

    /// Lance la transcription du média du clip.
    pub fn start(&mut self, ai: Ai, project: Arc<Project>, media_id: Id) {
        let cancel = Arc::new(AtomicBool::new(false));
        let c = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("kino-transcription".into()).spawn(move || {
            let _ = tx.send(kino_agent::transcription::transcribe(&ai, &project, media_id, None, &c));
        });
        match spawned {
            Ok(_) => {
                self.message = None;
                self.job = Some(Job { cancel, done: rx });
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    fn poll(&mut self, lang: Lang) -> Option<Asked> {
        let job = self.job.as_ref()?;
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("le fil de la transcription s'est arrêté".into()),
        };
        self.job = None;
        match result {
            Ok(cmd) => {
                self.message = Some(i18n::text(lang, "transcript.done").to_owned());
                Some(Asked::Commands(vec![cmd]))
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
    ) -> Option<Asked> {
        let mut out = self.poll(lang);
        if !self.open {
            return out;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        egui::Window::new(t("transcript.title"))
            .id(egui::Id::unique("fenetre-transcription"))
            .open(&mut open)
            .default_size([520.0, 380.0])
            .collapsible(false)
            .show(ctx, |ui| {
                if let Some(asked) = self.contents(ui, lang, snapshot, selection, ai) {
                    out = Some(asked);
                }
            });
        self.open = open;
        out
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
        ai: &Ai,
    ) -> Option<Asked> {
        let t = |key| i18n::text(lang, key);
        let project = &snapshot.project;
        let Some(clip) = chosen(project, selection) else {
            ui.label(RichText::new(t("transcript.choose")).weak());
            return None;
        };
        if self.clip != Some(clip.id) {
            self.clip = Some(clip.id);
            self.picked.clear();
            self.anchor = None;
        }
        let Source::Media(media_id) = clip.source else { return None };
        let media = project.media(media_id)?;
        let mut out = None;
        let Some(transcript) = &media.transcript else {
            ui.label(t("transcript.none"));
            match ai.transcriber() {
                Err(why) => {
                    ui.add(egui::Label::new(RichText::new(why).weak()).wrap());
                }
                Ok(_) => {
                    ui.horizontal(|ui| match &self.job {
                        None => {
                            if ui.button(t("transcript.run")).clicked() {
                                self.start(ai.clone(), Arc::clone(project), media_id);
                            }
                        }
                        Some(job) => {
                            ui.spinner();
                            ui.label(t("transcript.running"));
                            if ui.button(t("transcript.stop")).clicked() {
                                job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                    });
                }
            }
            if let Some(m) = &self.message {
                ui.label(m);
            }
            return None;
        };
        if !exact_mapping(clip) {
            ui.label(RichText::new(t("transcript.no_mapping")).weak());
        }
        let shown = |w: &kino_core::Word| source_to_sequence(clip, w.start).zip(source_to_sequence(clip, w.end));
        let shift = ui.input(|i| i.modifiers.shift);
        let all: Vec<WordRef> = transcript
            .segments
            .iter()
            .enumerate()
            .flat_map(|(s, seg)| (0..seg.words.len()).map(move |w| WordRef { segment: s, word: w }))
            .collect();
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for (si, seg) in transcript.segments.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if seg.words.is_empty() {
                        ui.label(RichText::new(&seg.text).weak());
                        return;
                    }
                    for (wi, w) in seg.words.iter().enumerate() {
                        let r = WordRef { segment: si, word: wi };
                        let Some((at, _)) = shown(w) else {
                            ui.label(RichText::new(&w.text).weak());
                            continue;
                        };
                        let picked = self.picked.contains(&r);
                        if ui.selectable_label(picked, &w.text).clicked() {
                            match (shift, self.anchor) {
                                (true, Some(anchor)) => {
                                    let (a, b) = (anchor.min(r), anchor.max(r));
                                    self.picked = all.iter().copied().filter(|x| *x >= a && *x <= b).collect();
                                }
                                _ => {
                                    self.picked = BTreeSet::from([r]);
                                    self.anchor = Some(r);
                                }
                            }
                            out = Some(Asked::Seek(at));
                        }
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            let can = !self.picked.is_empty();
            if ui.add_enabled(can, egui::Button::new(t("transcript.delete"))).clicked() {
                let picks: Vec<WordRef> = self.picked.iter().copied().collect();
                match word_ranges(clip, transcript, &picks, Time::from_secs(0.05)) {
                    Ok(ranges) => {
                        out = Some(Asked::Commands(vec![Command::RemoveRanges {
                            sequence_id: Some(project.main().id),
                            ranges,
                        }]));
                        self.picked.clear();
                        self.anchor = None;
                        self.message = Some(t("transcript.deleted").to_owned());
                    }
                    Err(e) => self.message = Some(e),
                }
            }
            if ui.add_enabled(can, egui::Button::new(t("transcript.clear"))).clicked() {
                self.picked.clear();
                self.anchor = None;
            }
            if ui.button(t("transcript.subtitles")).clicked() {
                let cues = clip_cues(clip, transcript);
                if cues.is_empty() {
                    self.message = Some(t("transcript.no_cues").to_owned());
                } else {
                    let n = cues.len();
                    out = Some(Asked::Commands(vec![Command::AddSubtitles {
                        sequence_id: Some(project.main().id),
                        track_id: None,
                        cues,
                        style: Default::default(),
                    }]));
                    self.message = Some(format!("{n} {}", t("transcript.cues")));
                }
            }
        });
        ui.label(RichText::new(t("transcript.help")).weak());
        if let Some(m) = &self.message {
            ui.label(m);
        }
        out
    }
}
