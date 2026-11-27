//! L'inspecteur : propriétés, effets et transition des clips sélectionnés.
//!
//! Il lit l'instantané et renvoie des lots de commandes, comme la timeline.
//! Un réglage n'est envoyé qu'une fois fini (bouton de la souris relâché,
//! champ quitté) : un geste = un seul undo. Pendant le geste, la valeur en
//! cours reste dans l'inspecteur (`pending`).
//!
//! Les contrôles des effets viennent de leur manifeste : un nombre borné
//! devient un curseur, un point deux champs, une couleur un sélecteur, un
//! booléen une case, un choix une liste.

use crate::i18n::{self, Lang};
use crate::icons::{self, Icon};
use crate::timeline_edit as edit;
use crate::timeline_ui::clip_name;
use crate::viewer::timecode;
use eframe::egui::{self, Ui};
use kino_agent::effect_presets;
use kino_agent::presets::{self, Preset};
use kino_core::{
    Clip, Color, Command, CutAlign, Fps, Id, Interp, Keyframe, Mask, MaskMode, MaskShape, Param, Point, PropSpec,
    Sequence, Source, Speed, Time, TrackKind, Value, BLEND_MODES, CLIP_PROPS, MASK_PROPS,
};
use kino_render::{EffectKind, EffectParam, Effects, ParamKind};
use kino_session::Snapshot;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Ce qu'un contrôle règle.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Prop(Id, &'static str),
    Param(Id, String),
    Speed(Id),
    /// Une propriété d'un masque : (clip, masque, nom).
    MaskProp(Id, Id, &'static str),
    /// Durée d'une transition, en images.
    TransitionFrames(Id),
}

#[derive(Default)]
pub struct InspectorOutput {
    /// Lots de commandes à envoyer à la session, chacun en un seul undo.
    pub batches: Vec<Vec<Command>>,
    /// Pour la barre d'état (préréglage enregistré, erreur).
    pub message: Option<String>,
}

pub struct InspectorPanel {
    effects: Arc<Effects>,
    /// Valeur en cours de réglage, pas encore envoyée.
    pending: HashMap<Field, Value>,
    /// Valeur envoyée : affichée jusqu'à l'instantané suivant, pour que le
    /// contrôle ne revienne pas un instant à l'ancienne valeur.
    sent: HashMap<Field, (Value, u64, Instant)>,
    /// Contrôles dessinés à cette image (les autres perdent leur réglage en cours).
    seen: HashSet<Field>,
    last_selection: BTreeSet<Id>,
    revision: u64,
    /// Les préréglages d'animation (intégrés et de l'utilisateur), lus à l'ouverture.
    presets: Vec<Preset>,
    /// L'animation copiée (le clip tel qu'il était), à coller sur d'autres.
    copied: Option<Clip>,
    /// Dossier des préréglages d'effets, et ceux qu'il contient (lus à l'ouverture du menu).
    effect_presets_dir: std::path::PathBuf,
    effect_presets: Option<Vec<effect_presets::Named>>,
    /// Le nom tapé pour enregistrer la pile d'effets du clip, tant que le champ est ouvert.
    saving: Option<String>,
    /// Le projet de l'image en cours (pour préparer les lots de préréglages).
    project: Option<Arc<kino_core::Project>>,
}

impl InspectorPanel {
    pub fn new(effects: Arc<Effects>) -> InspectorPanel {
        InspectorPanel {
            effects,
            pending: HashMap::new(),
            sent: HashMap::new(),
            seen: HashSet::new(),
            last_selection: BTreeSet::new(),
            revision: 0,
            presets: presets::load(Some(&presets::user_dir())).0,
            copied: None,
            effect_presets_dir: effect_presets::user_dir(),
            effect_presets: None,
            saving: None,
            project: None,
        }
    }

    /// Où lire et écrire les préréglages d'effets (tests).
    pub fn set_effect_presets_dir(&mut self, dir: std::path::PathBuf) {
        self.effect_presets_dir = dir;
        self.effect_presets = None;
    }

    /// L'animation copiée, s'il y en a une.
    pub fn copied(&self) -> Option<&Clip> {
        self.copied.as_ref()
    }

    /// Les préréglages d'animation proposés.
    pub fn presets(&self) -> &[Preset] {
        &self.presets
    }

    /// Un réglage est-il en cours (geste pas encore fini) ?
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
        playhead: &mut Time,
    ) -> InspectorOutput {
        let t = |key| i18n::text(lang, key);
        let mut out = InspectorOutput::default();
        if *selection != self.last_selection {
            self.pending.clear();
            self.last_selection = selection.clone();
        }
        self.revision = snapshot.revision;
        self.project = Some(Arc::clone(&snapshot.project));
        self.sent.retain(|_, (_, rev, at)| *rev == snapshot.revision && at.elapsed() < Duration::from_secs(1));
        self.seen.clear();
        ui.heading(t("panel.inspector"));
        ui.separator();

        let project = &snapshot.project;
        let sequence = project.main();
        let clips: Vec<(usize, &Clip)> = selection.iter().filter_map(|id| edit::locate(sequence, *id)).collect();
        let Some((_, first)) = clips.first() else {
            ui.label(egui::RichText::new(t("inspector.empty")).weak());
            return out;
        };
        let group = edit::group(sequence, first.id);
        if clips.iter().any(|(_, c)| !group.contains(&c.id)) {
            ui.label(egui::RichText::new(t("inspector.many").replace("{n}", &clips.len().to_string())).weak());
            return out;
        }
        // L'image d'abord, puis le son.
        let mut clips = clips;
        clips.sort_by_key(|(ti, c)| (sequence.tracks[*ti].kind != TrackKind::Video, *ti, c.start));

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (ti, clip) in clips {
                let kind = sequence.tracks[ti].kind;
                egui::CollapsingHeader::new(egui::RichText::new(clip_name(project, clip, lang)).strong())
                    .id_salt(("clip", clip.id))
                    .default_open(true)
                    .show(ui, |ui| {
                        self.clip(ui, lang, sequence, ti, clip, kind, playhead, &mut out);
                    });
                ui.add_space(6.0);
            }
        });
        // Un contrôle qui a disparu (clip réduit, effet retiré) abandonne son réglage.
        let seen = &self.seen;
        self.pending.retain(|field, _| seen.contains(field));
        out
    }

    /// Préréglages d'animation, copier et coller l'animation du clip.
    fn animation(
        &mut self,
        ui: &mut Ui,
        lang: Lang,
        sequence: &Sequence,
        clip: &Clip,
        kind: TrackKind,
        out: &mut InspectorOutput,
    ) {
        let t = |key| i18n::text(lang, key);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(t("inspector.animation")).id;
            if kind == TrackKind::Video {
                let frame = (sequence.settings.width, sequence.settings.height);
                let mut chosen = None;
                egui::ComboBox::from_id_salt(("preset", clip.id))
                    .selected_text(t("inspector.preset"))
                    .show_ui(ui, |ui| {
                        for preset in &self.presets {
                            let props: Vec<&str> = preset.props().collect();
                            // Un préréglage qui anime une propriété que ce clip n'a pas (le texte d'un titre) n'est pas proposé.
                            let fits = props
                                .iter()
                                .all(|p| PropSpec::find(p).is_some_and(|spec| spec.applies(kind, clip.source)));
                            if fits
                                && ui
                                    .selectable_label(false, &preset.label)
                                    .on_hover_text(&preset.description)
                                    .clicked()
                            {
                                chosen = Some(preset.clone());
                            }
                        }
                    })
                    .response
                    .labelled_by(label);
                if let Some(preset) = chosen {
                    match presets::apply(&preset, clip, frame, None) {
                        Ok(commands) => out.batches.push(commands),
                        Err(e) => tracing::warn!("préréglage {} : {e}", preset.name),
                    }
                }
            }
            let animated = clip.props.values().any(|p| matches!(p, Param::Animated(_)));
            if ui.add_enabled(animated, egui::Button::new(t("inspector.copy_animation"))).clicked() {
                self.copied = Some(clip.clone());
            }
            let pasted = self.copied.as_ref().map(|from| presets::paste(from, clip, kind, None)).unwrap_or_default();
            let can_paste = !pasted.is_empty();
            if ui.add_enabled(can_paste, egui::Button::new(t("inspector.paste_animation"))).clicked() {
                out.batches.push(pasted);
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn clip(
        &mut self,
        ui: &mut Ui,
        lang: Lang,
        sequence: &Sequence,
        ti: usize,
        clip: &Clip,
        kind: TrackKind,
        playhead: &mut Time,
        out: &mut InspectorOutput,
    ) {
        let t = |key| i18n::text(lang, key);
        let fps = sequence.settings.fps;
        ui.label(
            egui::RichText::new(format!(
                "{} – {}  ({})",
                timecode(clip.start, fps),
                timecode(clip.end(), fps),
                timecode(clip.duration, fps)
            ))
            .weak()
            .small(),
        );
        let local = *playhead - clip.start;
        let inside = local >= Time::ZERO && local < clip.duration;
        // Une clé se pose sur une image entière à l'intérieur du clip.
        let key_time = fps.snap_down(Time(local.0.clamp(0, (clip.duration - fps.frame()).0.max(0))));

        egui::Grid::new(("props", clip.id)).num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
            if matches!(clip.source, Source::Media(_) | Source::Sequence(_)) {
                let label = ui.label(t("clip.speed")).id;
                let current = Value::Number(clip.speed.ratio());
                let field = Field::Speed(clip.id);
                if let Some(Value::Number(ratio)) =
                    self.field(ui, field, current, |ui, v| number(ui, v, Some((-100.0, 100.0)), 0.01, Some("×"), label))
                {
                    let ratio = if ratio.abs() < 0.01 { 0.01_f64.copysign(ratio) } else { ratio };
                    out.batches.push(vec![Command::SetClipSpeed {
                        clip_id: clip.id,
                        speed: Speed::from_ratio(ratio),
                        keep_duration: false,
                    }]);
                }
                ui.end_row();
            }
            for spec in CLIP_PROPS.iter().filter(|p| p.applies(kind, clip.source)) {
                let label = ui.label(t(prop_key(spec.name)));
                label.context_menu(|ui| {
                    if ui.button(t("inspector.reset")).clicked() {
                        out.batches.push(vec![Command::SetClipProp {
                            clip_id: clip.id,
                            name: spec.name.into(),
                            value: spec.default_value(),
                        }]);
                        ui.close();
                    }
                });
                let current = clip.prop(spec.name, key_time.max(Time::ZERO)).unwrap_or_else(|| spec.default_value());
                let keys = match clip.props.get(spec.name) {
                    Some(Param::Animated(keys)) => keys.as_slice(),
                    _ => &[],
                };
                let choices: Vec<(String, String)> =
                    spec.choices().iter().map(|c| (c.to_string(), t(choice_key(c)).to_string())).collect();
                let range = spec.range();
                let step = prop_step(spec);
                let field = Field::Prop(clip.id, spec.name);
                let edited = self.field(ui, field, current.clone(), |ui, v| {
                    value_widget(
                        ui,
                        v,
                        range,
                        step,
                        &choices,
                        egui::IdSalt::new(("prop", clip.id, spec.name)),
                        label.id,
                    )
                });
                if let Some(value) = edited {
                    let command = if keys.is_empty() {
                        Command::SetClipProp { clip_id: clip.id, name: spec.name.into(), value }
                    } else {
                        Command::SetClipKeyframe {
                            clip_id: clip.id,
                            prop: spec.name.into(),
                            time: key_time,
                            value,
                            interp: interp_at(keys, key_time),
                        }
                    };
                    out.batches.push(vec![command]);
                }
                if spec.animatable() {
                    let (set, unset) = (
                        Command::SetClipKeyframe {
                            clip_id: clip.id,
                            prop: spec.name.into(),
                            time: key_time,
                            value: current,
                            interp: Interp::default(),
                        },
                        Command::RemoveClipKeyframe { clip_id: clip.id, prop: spec.name.into(), time: key_time },
                    );
                    key_buttons(ui, lang, keys, key_time, inside, clip.start, playhead, set, unset, out);
                }
                ui.end_row();
            }
        });

        self.animation(ui, lang, sequence, clip, kind, out);

        ui.add_space(8.0);
        ui.label(egui::RichText::new(t("inspector.effects")).strong());
        // Le registre en service à cette image (un agent peut en mettre un autre).
        let effects = self.effects.current();
        for effect in &clip.effects {
            ui.horizontal(|ui| {
                let spec = effects.get(&effect.kind);
                let name = spec.map_or(effect.kind.as_str(), |s| s.label.as_str());
                let label = ui.label(name);
                if let Some(spec) = spec {
                    label.on_hover_text(&spec.description);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t("inspector.remove")).on_hover_text(t("inspector.remove_effect")).clicked() {
                        out.batches.push(vec![Command::RemoveEffect { effect_id: effect.id }]);
                    }
                });
            });
            let Some(spec) = effects.get(&effect.kind).cloned() else {
                ui.label(egui::RichText::new(t("inspector.unknown_effect")).weak().small());
                continue;
            };
            egui::Grid::new(("effect", effect.id)).num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
                for param in &spec.params {
                    let label = ui.label(&param.name);
                    if !param.description.is_empty() {
                        label.clone().on_hover_text(&param.description);
                    }
                    label.context_menu(|ui| {
                        if ui.button(t("inspector.reset")).clicked() {
                            out.batches.push(vec![Command::SetParam {
                                effect_id: effect.id,
                                name: param.name.clone(),
                                value: param.default.clone(),
                            }]);
                            ui.close();
                        }
                    });
                    let stored = effect.params.get(&param.name);
                    let current = stored.map_or_else(|| param.default.clone(), |p| p.sample(key_time));
                    let keys = match stored {
                        Some(Param::Animated(keys)) => keys.as_slice(),
                        _ => &[],
                    };
                    if param.kind == ParamKind::Lut {
                        if let Some(path) = lut_picker(ui, lang, &current, label.id) {
                            out.batches.push(vec![Command::SetParam {
                                effect_id: effect.id,
                                name: param.name.clone(),
                                value: Value::Text(path),
                            }]);
                        }
                        ui.end_row();
                        continue;
                    }
                    let range = param_range(param);
                    let step = range.map_or(1.0, |(lo, hi)| ((hi - lo) / 200.0).max(0.001));
                    let choices: Vec<(String, String)> = param.options.iter().map(|o| (o.clone(), o.clone())).collect();
                    let field = Field::Param(effect.id, param.name.clone());
                    let edited = self.field(ui, field, current.clone(), |ui, v| {
                        value_widget(
                            ui,
                            v,
                            range,
                            step,
                            &choices,
                            egui::IdSalt::new(("param", effect.id, param.name.as_str())),
                            label.id,
                        )
                    });
                    if let Some(value) = edited {
                        let command = if keys.is_empty() {
                            Command::SetParam { effect_id: effect.id, name: param.name.clone(), value }
                        } else {
                            Command::SetKeyframe {
                                effect_id: effect.id,
                                param: param.name.clone(),
                                time: key_time,
                                value,
                                interp: interp_at(keys, key_time),
                            }
                        };
                        out.batches.push(vec![command]);
                    }
                    if matches!(param.kind, ParamKind::Number | ParamKind::Point | ParamKind::Color) {
                        let (set, unset) = (
                            Command::SetKeyframe {
                                effect_id: effect.id,
                                param: param.name.clone(),
                                time: key_time,
                                value: current,
                                interp: Interp::default(),
                            },
                            Command::RemoveKeyframe { effect_id: effect.id, param: param.name.clone(), time: key_time },
                        );
                        key_buttons(ui, lang, keys, key_time, inside, clip.start, playhead, set, unset, out);
                    }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
        }
        // Un clip d'une piste audio prend les effets audio, un clip vidéo les effets vidéo.
        let want = if kind == TrackKind::Video { EffectKind::Effect } else { EffectKind::Audio };
        let mut available: Vec<_> = effects.iter().filter(|s| s.kind == want).collect();
        available.sort_by(|a, b| a.label.cmp(&b.label));
        ui.menu_button(t("inspector.add_effect"), |ui| {
            for spec in available {
                if ui.button(&spec.label).on_hover_text(&spec.description).clicked() {
                    out.batches.push(vec![Command::AddEffect {
                        clip_id: clip.id,
                        kind: spec.name.clone(),
                        params: Default::default(),
                    }]);
                }
            }
        });

        self.effect_presets(ui, lang, clip, kind, out);

        if kind != TrackKind::Video {
            return;
        }
        self.masks(ui, lang, sequence, clip, key_time, out);

        ui.add_space(8.0);
        ui.label(egui::RichText::new(t("inspector.transition")).strong());
        self.transition(ui, lang, sequence, ti, clip, out);
    }

    /// Préréglages d'effets : en poser un de ce type de piste, ou enregistrer la
    /// pile d'effets du clip sous un nom.
    fn effect_presets(&mut self, ui: &mut Ui, lang: Lang, clip: &Clip, kind: TrackKind, out: &mut InspectorOutput) {
        let t = |key| i18n::text(lang, key);
        ui.horizontal_wrapped(|ui| {
            let response = ui.menu_button(t("inspector.effect_presets"), |ui| {
                let dir = self.effect_presets_dir.clone();
                let list = self.effect_presets.get_or_insert_with(|| effect_presets::load(Some(&dir)).0);
                let mine: Vec<_> = list.iter().filter(|p| p.preset.track == kind).collect();
                if mine.is_empty() {
                    ui.label(egui::RichText::new(t("effects.no_presets")).weak());
                }
                for preset in mine {
                    if ui.button(&preset.preset.label).on_hover_text(&preset.preset.description).clicked() {
                        let project = self.project.as_deref().expect("posé au début de show");
                        let result = effect_presets::commands(project, preset, &[clip.id], false)
                            .and_then(|c| effect_presets::resolve(project, c));
                        match result {
                            Ok(commands) => out.batches.push(commands),
                            Err(e) => out.message = Some(e),
                        }
                    }
                }
            });
            if response.response.clicked() {
                // Relu à chaque ouverture : un préréglage écrit par un agent apparaît.
                self.effect_presets = None;
            }
            if !clip.effects.is_empty() && self.saving.is_none() && ui.button(t("inspector.save_effects")).clicked() {
                self.saving = Some(String::new());
            }
        });
        let Some(name) = &mut self.saving else { return };
        let mut done = false;
        ui.horizontal(|ui| {
            let label = ui.label(t("inspector.preset_name")).id;
            let field = ui.text_edit_singleline(name).labelled_by(label);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(t("inspector.save")).clicked() || enter {
                let project = self.project.as_deref().expect("posé au début de show");
                let slug: String = name
                    .trim()
                    .to_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                let slug = if slug.starts_with(|c: char| c.is_ascii_lowercase()) { slug } else { format!("p_{slug}") };
                let label = name.trim();
                out.message = Some(
                    match effect_presets::save(&self.effect_presets_dir, project, clip.id, &slug, Some(label), "") {
                        Ok((path, _)) => format!("{} {}", t("inspector.preset_saved"), path.display()),
                        Err(e) => e,
                    },
                );
                self.effect_presets = None;
                done = true;
            }
            if ui.button(t("inspector.cancel")).clicked() {
                done = true;
            }
        });
        if done {
            self.saving = None;
        }
    }

    /// Les masques du clip : forme, mode, inversion, réglages ; en ajouter, en retirer.
    /// Une propriété animée se règle à la clé de la tête de lecture (toute
    /// l'animation est renvoyée d'un coup, un seul Ctrl+Z).
    fn masks(
        &mut self,
        ui: &mut Ui,
        lang: Lang,
        sequence: &Sequence,
        clip: &Clip,
        key_time: Time,
        out: &mut InspectorOutput,
    ) {
        let t = |key| i18n::text(lang, key);
        ui.add_space(8.0);
        ui.label(egui::RichText::new(t("inspector.masks")).strong());
        for (n, mask) in clip.masks.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{} {} · {}", t("inspector.mask"), n + 1, t(shape_key(mask.shape))));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t("inspector.remove")).on_hover_text(t("inspector.remove_mask")).clicked() {
                        out.batches.push(vec![Command::RemoveMask { clip_id: clip.id, mask_id: mask.id }]);
                    }
                });
            });
            egui::Grid::new(("mask", clip.id, mask.id)).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                let label = ui.label(t("mask.mode")).id;
                let mut mode = mask.mode;
                egui::ComboBox::from_id_salt(("mask-mode", clip.id, mask.id))
                    .selected_text(t(mode_key(mode)))
                    .show_ui(ui, |ui| {
                        for m in [MaskMode::Add, MaskMode::Subtract, MaskMode::Intersect] {
                            ui.selectable_value(&mut mode, m, t(mode_key(m)));
                        }
                    })
                    .response
                    .labelled_by(label);
                if mode != mask.mode {
                    out.batches.push(vec![Command::SetMask {
                        clip_id: clip.id,
                        mask_id: mask.id,
                        mode: Some(mode),
                        inverted: None,
                    }]);
                }
                ui.end_row();
                let label = ui.label(t("mask.inverted")).id;
                let mut inverted = mask.inverted;
                if ui.checkbox(&mut inverted, "").labelled_by(label).changed() {
                    out.batches.push(vec![Command::SetMask {
                        clip_id: clip.id,
                        mask_id: mask.id,
                        mode: None,
                        inverted: Some(inverted),
                    }]);
                }
                ui.end_row();
                for spec in MASK_PROPS.iter().filter(|p| p.applies(mask.shape)) {
                    let label = ui.label(t(mask_prop_key(spec.name)));
                    label.clone().on_hover_text(spec.description);
                    let current = mask.prop(spec.name, key_time).unwrap_or_else(|| spec.default_value());
                    if let Value::Path(points) = &current {
                        // Un tracé se dessine (ou se donne par un agent) : ici, on dit seulement sa taille.
                        ui.label(egui::RichText::new(format!("{} {}", points.len(), t("mask.points"))).weak());
                        ui.end_row();
                        continue;
                    }
                    let step = if spec.range().is_some_and(|(lo, hi)| hi - lo <= 1.0) { 0.01 } else { 1.0 };
                    let field = Field::MaskProp(clip.id, mask.id, spec.name);
                    let edited = self.field(ui, field, current, |ui, v| {
                        value_widget(
                            ui,
                            v,
                            spec.range(),
                            step,
                            &[],
                            egui::IdSalt::new(("mask-prop", mask.id, spec.name)),
                            label.id,
                        )
                    });
                    if let Some(value) = edited {
                        out.batches.push(vec![mask_edit(clip.id, mask, spec.name, key_time, value)]);
                    }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
        }
        ui.menu_button(t("inspector.add_mask"), |ui| {
            for shape in [MaskShape::Rectangle, MaskShape::Ellipse, MaskShape::Path] {
                if ui.button(t(shape_key(shape))).clicked() {
                    // Une boîte de la moitié de l'image, au centre : visible tout de suite.
                    let (w, h) = (sequence.settings.width as f64, sequence.settings.height as f64);
                    let props = match shape {
                        MaskShape::Path => Default::default(),
                        _ => [("size".to_string(), Value::Point(Point { x: w / 2.0, y: h / 2.0 }))].into(),
                    };
                    out.batches.push(vec![Command::AddMask {
                        clip_id: clip.id,
                        shape,
                        mode: MaskMode::Add,
                        inverted: false,
                        props,
                    }]);
                }
            }
        });
    }

    /// La transition vers le clip suivant, s'il touche celui-ci.
    fn transition(
        &mut self,
        ui: &mut Ui,
        lang: Lang,
        sequence: &Sequence,
        ti: usize,
        clip: &Clip,
        out: &mut InspectorOutput,
    ) {
        let t = |key| i18n::text(lang, key);
        let fps = sequence.settings.fps;
        let track = &sequence.tracks[ti];
        let effects = self.effects.current();
        let mut kinds: Vec<_> = effects.iter().filter(|s| s.kind == EffectKind::Transition).collect();
        kinds.sort_by(|a, b| a.label.cmp(&b.label));
        let label_of = |kind: &str| effects.get(kind).map_or(kind.to_string(), |s| s.label.clone());

        let Some(existing) = track.transitions.iter().find(|tr| tr.left == clip.id) else {
            if !track.clips.iter().any(|c| c.start == clip.end()) {
                ui.label(egui::RichText::new(t("inspector.no_neighbor")).weak().small());
                return;
            }
            ui.menu_button(t("inspector.add_transition"), |ui| {
                for spec in &kinds {
                    if ui.button(&spec.label).on_hover_text(&spec.description).clicked() {
                        out.batches.push(vec![Command::AddTransition {
                            clip_id: clip.id,
                            kind: spec.name.clone(),
                            duration: fps.frames_to_time(default_frames(fps)),
                            align: CutAlign::default(),
                            params: Default::default(),
                        }]);
                    }
                }
            });
            return;
        };
        // Pas de commande « modifier une transition » : on la remplace, en un seul undo.
        let replace = |kind: &str, duration: Time, align: CutAlign| {
            vec![
                Command::RemoveTransition { transition_id: existing.id },
                Command::AddTransition {
                    clip_id: existing.left,
                    kind: kind.into(),
                    duration,
                    align,
                    params: existing.params.clone(),
                },
            ]
        };
        egui::Grid::new(("transition", existing.id)).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            let label = ui.label(t("inspector.kind")).id;
            egui::ComboBox::from_id_salt(("transition_kind", existing.id))
                .selected_text(label_of(&existing.kind))
                .show_ui(ui, |ui| {
                    for spec in &kinds {
                        if ui.selectable_label(spec.name == existing.kind, &spec.label).clicked()
                            && spec.name != existing.kind
                        {
                            out.batches.push(replace(&spec.name, existing.duration, existing.align));
                        }
                    }
                })
                .response
                .labelled_by(label);
            ui.end_row();

            let duration_label = ui.label(t("clip.duration")).id;
            let frames = (existing.duration.0 as f64 / fps.frame().0 as f64).round();
            let field = Field::TransitionFrames(existing.id);
            let suffix = t("inspector.frames");
            if let Some(Value::Number(n)) = self.field(ui, field, Value::Number(frames), |ui, v| {
                number(ui, v, Some((1.0, 600.0)), 0.2, Some(suffix), duration_label)
            }) {
                out.batches.push(replace(
                    &existing.kind,
                    fps.frames_to_time(n.round().max(1.0) as i64),
                    existing.align,
                ));
            }
            ui.end_row();

            let align_label = ui.label(t("inspector.align")).id;
            egui::ComboBox::from_id_salt(("transition_align", existing.id))
                .selected_text(t(align_key(existing.align)))
                .show_ui(ui, |ui| {
                    for align in [CutAlign::Center, CutAlign::StartAtCut, CutAlign::EndAtCut] {
                        if ui.selectable_label(align == existing.align, t(align_key(align))).clicked()
                            && align != existing.align
                        {
                            out.batches.push(replace(&existing.kind, existing.duration, align));
                        }
                    }
                })
                .response
                .labelled_by(align_label);
            ui.end_row();
        });
        if ui.button(t("inspector.remove_transition")).clicked() {
            out.batches.push(vec![Command::RemoveTransition { transition_id: existing.id }]);
        }
    }

    /// Dessine un contrôle et rend la valeur à envoyer quand le geste est fini.
    fn field(
        &mut self,
        ui: &mut Ui,
        field: Field,
        current: Value,
        draw: impl FnOnce(&mut Ui, &mut Value) -> Edit,
    ) -> Option<Value> {
        let mut value = match (self.pending.get(&field), self.sent.get(&field)) {
            (Some(v), _) => v.clone(),
            (None, Some((v, _, _))) => v.clone(),
            (None, None) => current.clone(),
        };
        let edit = draw(ui, &mut value);
        self.seen.insert(field.clone());
        if edit.changed {
            self.pending.insert(field.clone(), value);
        }
        let released = !ui.input(|i| i.pointer.any_down());
        if self.pending.contains_key(&field) && released && !edit.focused {
            let value = self.pending.remove(&field).unwrap();
            if value != current {
                self.sent.insert(field, (value.clone(), self.revision, Instant::now()));
                return Some(value);
            }
        }
        None
    }
}

/// Ce que l'utilisateur fait d'un contrôle à cette image.
#[derive(Clone, Copy, Default)]
pub struct Edit {
    changed: bool,
    /// Le clavier y est encore (saisie en cours) : on attend qu'il en sorte.
    focused: bool,
}

impl Edit {
    fn of(r: &egui::Response) -> Edit {
        Edit { changed: r.changed(), focused: r.has_focus() }
    }

    fn and(self, other: Edit) -> Edit {
        Edit { changed: self.changed || other.changed, focused: self.focused || other.focused }
    }
}

/// Le fichier `.cube` d'un paramètre de table de couleurs : son nom (chemin
/// complet au survol), « Choisir… » et de quoi le retirer. Rend le nouveau
/// chemin (vide pour retirer) quand il change.
fn lut_picker(ui: &mut Ui, lang: Lang, current: &Value, label: egui::Id) -> Option<String> {
    let t = |key| i18n::text(lang, key);
    let path = match current {
        Value::Text(p) => p.as_str(),
        _ => "",
    };
    let mut chosen = None;
    ui.horizontal(|ui| {
        if path.is_empty() {
            ui.label(egui::RichText::new(t("inspector.lut_none")).weak()).labelled_by(label);
        } else {
            let name = std::path::Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy());
            ui.label(name.as_ref()).on_hover_text(path).labelled_by(label);
        }
        if ui.small_button(t("inspector.lut_choose")).clicked() {
            let dialog =
                rfd::FileDialog::new().set_title(t("inspector.lut_choose")).add_filter("LUT", &["cube", "CUBE"]);
            if let Some(file) = dialog.pick_file() {
                chosen = Some(file.to_string_lossy().into_owned());
            }
        }
        if !path.is_empty() && ui.small_button("×").on_hover_text(t("inspector.lut_clear")).clicked() {
            chosen = Some(String::new());
        }
    });
    chosen
}

/// Le contrôle qui convient à la valeur : case, liste, champ de texte,
/// curseur, deux champs pour un point, sélecteur de couleur.
fn value_widget(
    ui: &mut Ui,
    value: &mut Value,
    range: Option<(f64, f64)>,
    step: f64,
    choices: &[(String, String)],
    id: egui::IdSalt,
    label: egui::Id,
) -> Edit {
    match value {
        Value::Bool(b) => Edit::of(&ui.checkbox(b, "").labelled_by(label)),
        Value::Text(text) if !choices.is_empty() => {
            let shown = choices.iter().find(|(v, _)| v == text).map_or(text.as_str(), |(_, l)| l.as_str()).to_owned();
            let mut changed = false;
            egui::ComboBox::from_id_salt(id)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (v, name) in choices {
                        changed |= ui.selectable_value(text, v.clone(), name).changed();
                    }
                })
                .response
                .labelled_by(label);
            Edit { changed, focused: false }
        }
        Value::Text(text) => {
            Edit::of(&ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(160.0)).labelled_by(label))
        }
        Value::Number(n) => number_f64(ui, n, range, step, None, label),
        Value::Point(Point { x, y }) => {
            ui.horizontal(|ui| {
                let a = Edit::of(
                    &ui.add(egui::DragValue::new(x).speed(step).prefix("x ").max_decimals(3)).labelled_by(label),
                );
                let b = Edit::of(
                    &ui.add(egui::DragValue::new(y).speed(step).prefix("y ").max_decimals(3)).labelled_by(label),
                );
                a.and(b)
            })
            .inner
        }
        Value::Path(points) => Edit::of(&ui.label(format!("{} ×", points.len())).labelled_by(label)),
        Value::Color(Color { r, g, b, a }) => {
            let to_u8 = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            let mut rgba = [to_u8(*r), to_u8(*g), to_u8(*b), to_u8(*a)];
            let response = ui.color_edit_button_srgba_unmultiplied(&mut rgba).labelled_by(label);
            if response.changed() {
                [*r, *g, *b, *a] = rgba.map(|c| c as f64 / 255.0);
            }
            Edit::of(&response)
        }
    }
}

/// Un nombre : curseur et champ s'il est borné, champ seul sinon.
fn number(
    ui: &mut Ui,
    value: &mut Value,
    range: Option<(f64, f64)>,
    step: f64,
    suffix: Option<&str>,
    label: egui::Id,
) -> Edit {
    let Value::Number(n) = value else {
        return Edit::default();
    };
    number_f64(ui, n, range, step, suffix, label)
}

fn number_f64(
    ui: &mut Ui,
    n: &mut f64,
    range: Option<(f64, f64)>,
    step: f64,
    suffix: Option<&str>,
    label: egui::Id,
) -> Edit {
    let field = |n| drag(n, step, suffix);
    match range {
        Some((lo, hi)) if hi.is_finite() && hi - lo <= 200.0 => {
            ui.horizontal(|ui| {
                let slider = ui.add(egui::Slider::new(n, lo..=hi).show_value(false)).labelled_by(label);
                Edit::of(&slider).and(Edit::of(&ui.add(field(n).range(lo..=hi)).labelled_by(label)))
            })
            .inner
        }
        Some((lo, hi)) => {
            // Strictement positif (borne haute infinie) : on garde un minimum au-dessus de zéro.
            // Une plage large mais finie (0 à 720) garde ses vraies bornes : 0 y est permis.
            let lo = if lo == 0.0 && hi.is_infinite() { 0.01 } else { lo };
            let hi = if hi.is_finite() { hi } else { 1e6 };
            Edit::of(&ui.add(field(n).range(lo..=hi)).labelled_by(label))
        }
        None => Edit::of(&ui.add(field(n)).labelled_by(label)),
    }
}

fn drag<'a>(n: &'a mut f64, step: f64, suffix: Option<&'a str>) -> egui::DragValue<'a> {
    let drag = egui::DragValue::new(n).speed(step).max_decimals(3);
    match suffix {
        Some(suffix) => drag.suffix(suffix),
        None => drag,
    }
}

/// Précédente, poser/retirer, suivante : les images clés d'un réglage.
#[allow(clippy::too_many_arguments)]
fn key_buttons(
    ui: &mut Ui,
    lang: Lang,
    keys: &[Keyframe],
    at: Time,
    inside: bool,
    clip_start: Time,
    playhead: &mut Time,
    set: Command,
    unset: Command,
    out: &mut InspectorOutput,
) {
    let t = |key| i18n::text(lang, key);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let previous = keys.iter().rev().find(|k| k.time < at).map(|k| k.time);
        let next = keys.iter().find(|k| k.time > at).map(|k| k.time);
        let here = inside && keys.iter().any(|k| k.time == at);
        if ui
            .add_enabled_ui(previous.is_some(), |ui| icons::small(ui, Icon::Previous, t("inspector.key_previous")))
            .inner
            .clicked()
        {
            *playhead = clip_start + previous.unwrap_or(at);
        }
        let label = if here { t("inspector.key_remove") } else { t("inspector.key_add") };
        if ui.add_enabled_ui(inside, |ui| icons::small(ui, Icon::Key { set: here }, label)).inner.clicked() {
            out.batches.push(vec![if here { unset } else { set }]);
        }
        if ui.add_enabled_ui(next.is_some(), |ui| icons::small(ui, Icon::Next, t("inspector.key_next"))).inner.clicked()
        {
            *playhead = clip_start + next.unwrap_or(at);
        }
    });
}

/// Une valeur modifiée là où une clé existe garde sa façon d'aller à la suivante.
fn interp_at(keys: &[Keyframe], at: Time) -> Interp {
    keys.iter().find(|k| k.time == at).map_or_else(Interp::default, |k| k.interp)
}

fn param_range(param: &EffectParam) -> Option<(f64, f64)> {
    match (param.min, param.max) {
        (Some(lo), Some(hi)) => Some((lo, hi)),
        (Some(lo), None) => Some((lo, f64::INFINITY)),
        _ => None,
    }
}

/// Pas d'un champ pour une propriété : fin pour une échelle, au pixel pour une position.
fn prop_step(spec: &PropSpec) -> f64 {
    match spec.name {
        "scale" => 0.01,
        "rotation" => 0.5,
        _ => spec.range().filter(|(lo, hi)| hi.is_finite() && hi > lo).map_or(1.0, |(lo, hi)| (hi - lo) / 200.0),
    }
}

/// Une seconde, ou une demi-seconde à faible cadence.
fn default_frames(fps: Fps) -> i64 {
    (Time::from_secs(1.0).0 / fps.frame().0).max(1)
}

/// Clé du texte d'une propriété (les noms viennent de `CLIP_PROPS`).
pub fn prop_key(name: &str) -> &'static str {
    match name {
        "position" => "prop.position",
        "scale" => "prop.scale",
        "rotation" => "prop.rotation",
        "anchor" => "prop.anchor",
        "opacity" => "prop.opacity",
        "blend_mode" => "prop.blend_mode",
        "volume" => "prop.volume",
        "pan" => "prop.pan",
        "color" => "prop.color",
        "text" => "prop.text",
        "font_size" => "prop.font_size",
        "font" => "prop.font",
        "weight" => "prop.weight",
        "style" => "prop.style",
        "align" => "prop.align",
        "line_height" => "prop.line_height",
        "letter_spacing" => "prop.letter_spacing",
        "reveal" => "prop.reveal",
        "outline_width" => "prop.outline_width",
        "outline_color" => "prop.outline_color",
        "matte" => "prop.matte",
        "motion_blur" => "prop.motion_blur",
        "speed_ramp" => "prop.speed_ramp",
        _ => "prop.unknown",
    }
}

/// La commande qui donne `value` à la propriété `name` d'un masque : une
/// valeur fixe, ou (propriété animée) la clé à `time` changée ou ajoutée.
fn mask_edit(clip_id: Id, mask: &Mask, name: &str, time: Time, value: Value) -> Command {
    match mask.props.get(name) {
        Some(Param::Animated(keys)) if !keys.is_empty() => {
            let mut keys = keys.clone();
            let interp = interp_at(&keys, time);
            keys.retain(|k| k.time != time);
            let at = keys.partition_point(|k| k.time < time);
            keys.insert(at, Keyframe { time, value, interp });
            Command::SetMaskAnimation { clip_id, mask_id: mask.id, prop: name.into(), keys }
        }
        _ => Command::SetMaskProp { clip_id, mask_id: mask.id, name: name.into(), value },
    }
}

/// Clé du texte d'une forme de masque.
pub fn shape_key(shape: MaskShape) -> &'static str {
    match shape {
        MaskShape::Rectangle => "mask.rectangle",
        MaskShape::Ellipse => "mask.ellipse",
        MaskShape::Path => "mask.path",
    }
}

/// Clé du texte d'un mode de combinaison de masques.
pub fn mode_key(mode: MaskMode) -> &'static str {
    match mode {
        MaskMode::Add => "mask.add",
        MaskMode::Subtract => "mask.subtract",
        MaskMode::Intersect => "mask.intersect",
    }
}

/// Clé du texte d'une propriété de masque (les noms viennent de `MASK_PROPS`).
pub fn mask_prop_key(name: &str) -> &'static str {
    match name {
        "center" => "mask.center",
        "size" => "mask.size",
        "roundness" => "mask.roundness",
        "path" => "mask.path_prop",
        "feather" => "mask.feather",
        "expansion" => "mask.expansion",
        "opacity" => "mask.opacity",
        _ => "prop.unknown",
    }
}

/// Clé du texte d'un choix de propriété (mode de fusion, style ou alignement d'un texte, cache).
pub fn choice_key(choice: &str) -> &'static str {
    match choice {
        "none" => "matte.none",
        "alpha" => "matte.alpha",
        "alpha_inverted" => "matte.alpha_inverted",
        "luma" => "matte.luma",
        "luma_inverted" => "matte.luma_inverted",
        "italic" => "text.italic",
        "left" => "text.left",
        "center" => "text.center",
        "right" => "text.right",
        _ => blend_key(choice),
    }
}

/// Clé du texte d'un mode de fusion (les noms viennent de `BLEND_MODES`).
pub fn blend_key(mode: &str) -> &'static str {
    debug_assert!(BLEND_MODES.contains(&mode) || mode == "normal");
    match mode {
        "normal" => "blend.normal",
        "add" => "blend.add",
        "multiply" => "blend.multiply",
        "screen" => "blend.screen",
        "overlay" => "blend.overlay",
        "darken" => "blend.darken",
        "lighten" => "blend.lighten",
        "difference" => "blend.difference",
        _ => "blend.unknown",
    }
}

fn align_key(align: CutAlign) -> &'static str {
    match align {
        CutAlign::Center => "align.center",
        CutAlign::StartAtCut => "align.start",
        CutAlign::EndAtCut => "align.end",
    }
}
