//! Fenêtre « Effets et transitions » (Affichage → Effets et transitions…) :
//! la bibliothèque des effets vidéo, des transitions, des effets audio et des
//! préréglages d'effets, avec leur description. « Poser » met l'élément sur
//! les clips choisis : un effet sur ceux de son type de piste, une transition
//! vers le clip suivant de chaque clip choisi qui en a un, un préréglage sur
//! ceux de son type de piste. Chaque clic = un seul Ctrl+Z.

use crate::actions::fold;
use crate::i18n::{self, Lang};
use eframe::egui;
use kino_agent::effect_presets::{self, Named};
use kino_core::{Command, CutAlign, Id, Project, Time, TrackKind};
use kino_render::{EffectKind, Effects};
use kino_session::Snapshot;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

pub struct EffectsWindow {
    pub open: bool,
    effects: Arc<Effects>,
    presets_dir: PathBuf,
    /// Les préréglages lus à l'ouverture (et après « Relire »).
    presets: Option<Vec<Named>>,
    filter: String,
}

/// Ce qu'un clic demande : des commandes, ou un message pour la barre d'état.
pub enum Asked {
    Commands(Vec<Command>),
    Message(String),
}

impl EffectsWindow {
    pub fn new(effects: Arc<Effects>) -> EffectsWindow {
        EffectsWindow {
            open: false,
            effects,
            presets_dir: effect_presets::user_dir(),
            presets: None,
            filter: String::new(),
        }
    }

    /// Où lire les préréglages d'effets (tests).
    pub fn set_presets_dir(&mut self, dir: PathBuf) {
        self.presets_dir = dir;
        self.presets = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
    ) -> Option<Asked> {
        if !self.open {
            self.presets = None;
            return None;
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        let mut asked = None;
        egui::Window::new(t("effects.title"))
            .id(egui::Id::unique("fenetre-effets"))
            .open(&mut open)
            .default_size([360.0, 480.0])
            .collapsible(false)
            .show(ctx, |ui| asked = self.contents(ui, lang, &snapshot.project, selection));
        self.open = open;
        asked
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        project: &Project,
        selection: &BTreeSet<Id>,
    ) -> Option<Asked> {
        let t = |key| i18n::text(lang, key);
        if self.presets.is_none() {
            self.presets = Some(effect_presets::load(Some(&self.presets_dir)).0);
        }
        let registry = self.effects.current();
        ui.horizontal(|ui| {
            let label = ui.label(t("effects.search")).id;
            ui.text_edit_singleline(&mut self.filter).labelled_by(label);
        });
        let hint = if selection.is_empty() { t("effects.hint_none") } else { t("effects.hint") };
        ui.label(egui::RichText::new(hint).weak().small());
        // Sans accents ni majuscules : « egaliseur » trouve « Égaliseur ».
        let needle = fold(&self.filter);
        let keep = |label: &str, description: &str, name: &str| {
            needle.is_empty() || [label, description, name].iter().any(|s| fold(s).contains(&needle))
        };
        let mut asked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (title, kind) in [
                ("effects.video", EffectKind::Effect),
                ("effects.transitions", EffectKind::Transition),
                ("effects.audio", EffectKind::Audio),
            ] {
                let mut specs: Vec<_> =
                    registry.iter().filter(|s| s.kind == kind && keep(&s.label, &s.description, &s.name)).collect();
                specs.sort_by_key(|s| fold(&s.label));
                egui::CollapsingHeader::new(t(title)).default_open(true).show(ui, |ui| {
                    for spec in specs {
                        if row(ui, lang, &spec.label, &spec.description, !selection.is_empty()) {
                            asked = Some(match kind {
                                EffectKind::Transition => transitions(project, selection, &spec.name, lang),
                                _ => {
                                    let track =
                                        if kind == EffectKind::Audio { TrackKind::Audio } else { TrackKind::Video };
                                    add_effects(project, selection, &spec.name, track, lang)
                                }
                            });
                        }
                    }
                });
            }
            let presets = self.presets.as_deref().unwrap_or(&[]);
            egui::CollapsingHeader::new(t("effects.presets")).default_open(true).show(ui, |ui| {
                if presets.is_empty() {
                    ui.label(egui::RichText::new(t("effects.no_presets")).weak().small());
                }
                for preset in presets.iter().filter(|p| keep(&p.preset.label, &p.preset.description, &p.name)) {
                    let kinds: Vec<_> = preset.preset.effects.iter().map(|e| e.kind.as_str()).collect();
                    let description = format!("{} ({})", preset.preset.description, kinds.join(", "));
                    if row(ui, lang, &preset.preset.label, description.trim(), !selection.is_empty()) {
                        asked = Some(apply_preset(project, selection, preset));
                    }
                }
            });
        });
        if ui.small_button(t("effects.reload")).clicked() {
            self.presets = None;
        }
        asked
    }
}

/// Une ligne : le nom (description au survol) et « Poser ». Vrai si cliqué.
fn row(ui: &mut egui::Ui, lang: Lang, label: &str, description: &str, enabled: bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(label).on_hover_text(description);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = ui.add_enabled(enabled, egui::Button::new(i18n::text(lang, "effects.apply")).small());
            clicked = button.on_hover_text(format!("{label} : {description}")).clicked();
        });
    });
    clicked
}

/// Les clips choisis qui sont sur une piste de ce type.
fn chosen(project: &Project, selection: &BTreeSet<Id>, kind: TrackKind) -> Vec<Id> {
    project
        .main()
        .tracks
        .iter()
        .filter(|t| t.kind == kind)
        .flat_map(|t| &t.clips)
        .filter(|c| selection.contains(&c.id))
        .map(|c| c.id)
        .collect()
}

fn add_effects(project: &Project, selection: &BTreeSet<Id>, name: &str, track: TrackKind, lang: Lang) -> Asked {
    let clips = chosen(project, selection, track);
    if clips.is_empty() {
        let key = if track == TrackKind::Audio { "effects.need_audio" } else { "effects.need_video" };
        return Asked::Message(i18n::text(lang, key).into());
    }
    Asked::Commands(
        clips
            .into_iter()
            .map(|clip_id| Command::AddEffect { clip_id, kind: name.into(), params: Default::default() })
            .collect(),
    )
}

/// Une transition d'une seconde vers le clip suivant, pour chaque clip choisi
/// collé à un suivant et qui n'en a pas déjà une.
fn transitions(project: &Project, selection: &BTreeSet<Id>, name: &str, lang: Lang) -> Asked {
    let seq = project.main();
    let fps = seq.settings.fps;
    let frames = (Time::from_secs(1.0).0 / fps.frame().0).max(1);
    let mut out = Vec::new();
    for track in &seq.tracks {
        for clip in track.clips.iter().filter(|c| selection.contains(&c.id)) {
            let touching = track.clips.iter().any(|c| c.start == clip.end());
            let has = track.transitions.iter().any(|tr| tr.left == clip.id);
            if touching && !has {
                out.push(Command::AddTransition {
                    clip_id: clip.id,
                    kind: name.into(),
                    duration: fps.frames_to_time(frames),
                    align: CutAlign::default(),
                    params: Default::default(),
                });
            }
        }
    }
    if out.is_empty() {
        return Asked::Message(i18n::text(lang, "effects.need_cut").into());
    }
    Asked::Commands(out)
}

fn apply_preset(project: &Project, selection: &BTreeSet<Id>, preset: &Named) -> Asked {
    let clips = chosen(project, selection, preset.preset.track);
    let result = effect_presets::commands(project, preset, &clips, false)
        .and_then(|commands| effect_presets::resolve(project, commands));
    match result {
        Ok(commands) if !commands.is_empty() => Asked::Commands(commands),
        Ok(_) => Asked::Message(format!("« {} » : aucun clip choisi de ce type de piste", preset.preset.label)),
        Err(e) => Asked::Message(e),
    }
}
