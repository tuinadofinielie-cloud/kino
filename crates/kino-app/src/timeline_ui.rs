//! Le panneau de la timeline : règle et repères, pistes, clips (nom,
//! vignette, forme d'onde), transitions, tête de lecture, zoom et défilement,
//! et le montage à la souris.
//!
//! Molette : avancer ou reculer dans le temps ; Ctrl+molette : zoom autour de
//! la souris ; Alt+molette : faire défiler les pistes. Règle : placer la tête
//! de lecture. Clip : clic pour choisir (Ctrl : ajouter ou retirer, Maj :
//! ajouter), glisser pour déplacer (aussi vers une autre piste du même type),
//! glisser un bord pour rogner. Fond : glisser pour choisir au cadre.
//! Suppr : supprimer ; Maj+Suppr : supprimer et refermer le trou ; Ctrl+B :
//! couper à la tête de lecture ; Ctrl+A : tout choisir ; S : aimantation ;
//! Échap : annuler le geste ou vider le choix. Un média glissé depuis la
//! bibliothèque se pose là où on le lâche.
//!
//! Le panneau ne touche pas au projet : chaque geste devient un lot de
//! commandes (voir [`crate::timeline_edit`]) que l'application envoie à la
//! session.

use crate::actions::{Action, Keymap};
use crate::i18n::{self, Lang};
use crate::library_ui::{FileStatus, LibraryPanel, MediaDrag};
use crate::theme;
use crate::timeline::{rows, rows_height, ruler_steps, ticks, Row, TimeView};
use crate::timeline_edit::{self as edit, Edge};
use crate::viewer::timecode;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect, Sense, Shape, Stroke};
use kino_core::{
    Clip, Command, Generator, Id, Marker, MarkerColor, Project, Sequence, Source, Speed, Time, TrackKind, Value,
};
use kino_session::Snapshot;
use std::collections::BTreeSet;
use std::path::Path;

/// Largeur de la colonne des noms de pistes.
const HEADER_WIDTH: f32 = 120.0;
const RULER_HEIGHT: f32 = 26.0;
/// Bande du nom en haut d'un clip.
const LABEL_HEIGHT: f32 = 16.0;
/// Écart minimal entre deux timecodes de la règle.
const MAJOR_MIN_PX: f32 = 100.0;
/// Facteur d'un clic sur « + » ou « − ».
const ZOOM_STEP: f32 = 1.5;
/// Distance d'aimantation, en pixels.
const MAGNET_PX: f32 = 8.0;
/// Largeur de la prise d'un bord de clip, en pixels.
const EDGE_PX: f32 = 6.0;

/// Le geste en cours.
#[derive(Clone, Debug)]
enum Gesture {
    Scrub,
    Move { anchor: Id, moving: BTreeSet<Id>, origin: Pos2, delta: Time, track: Option<usize> },
    Trim { clip: Id, edge: Edge, at: Time },
    Marquee { origin: Pos2, now: Pos2, base: BTreeSet<Id> },
}

/// Ce qui se trouve sous la souris.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Ruler,
    Mute(usize),
    Lock(usize),
    Clip { id: Id, track: usize, edge: Option<Edge> },
    Lane,
    Nothing,
}

/// Un clip à l'écran, à la dernière mise en page.
#[derive(Clone, Copy, Debug)]
struct ClipBox {
    id: Id,
    track: usize,
    rect: Rect,
}

/// Ce que le panneau demande à l'application après une image.
#[derive(Debug, Default)]
pub struct TimelineOutput {
    /// Lots de commandes à envoyer à la session, chacun en un seul undo.
    pub batches: Vec<Vec<Command>>,
    /// Un geste impossible, à afficher dans la barre d'état.
    pub message: Option<String>,
}

pub struct TimelinePanel {
    pub view: TimeView,
    /// Aimantation des bords (S).
    pub magnet: bool,
    /// Les clips choisis.
    selection: BTreeSet<Id>,
    gesture: Option<Gesture>,
    /// Le média glissé depuis la bibliothèque : piste visée, début, valide ou non.
    drop_preview: Option<(usize, Time, Time, bool)>,
    /// Ajustée une fois, quand la séquence a une durée pour la première fois.
    fitted: bool,
    /// Tête de lecture à l'image précédente : si elle a bougé (flèches,
    /// boutons de la visionneuse), la vue la suit.
    last_playhead: Time,
    /// Défilement vertical des pistes, en pixels.
    scroll_y: f32,
    /// Largeur de la zone des pistes à la dernière image.
    width: f32,
    /// Mise en page de la dernière image.
    boxes: Vec<ClipBox>,
    row_rects: Vec<(Row, Rect, Rect)>,
    /// Règle et zone des pistes à la dernière image (tests).
    pub ruler: Rect,
    pub lanes: Rect,
}

impl Default for TimelinePanel {
    fn default() -> TimelinePanel {
        TimelinePanel {
            view: TimeView::default(),
            magnet: true,
            selection: BTreeSet::new(),
            gesture: None,
            drop_preview: None,
            fitted: false,
            last_playhead: Time::ZERO,
            scroll_y: 0.0,
            width: 0.0,
            boxes: Vec::new(),
            row_rects: Vec::new(),
            ruler: Rect::NOTHING,
            lanes: Rect::NOTHING,
        }
    }
}

impl TimelinePanel {
    /// Largeur de la zone des pistes à la dernière image (0 avant la première).
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn selection(&self) -> &BTreeSet<Id> {
        &self.selection
    }

    pub fn set_selection(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.selection = ids.into_iter().collect();
    }

    /// Le rectangle du clip `id` à la dernière image (tests, aides).
    pub fn clip_rect(&self, id: Id) -> Option<Rect> {
        self.boxes.iter().find(|b| b.id == id).map(|b| b.rect)
    }

    /// Le rectangle (zone des clips) de la piste `track_id` à la dernière image.
    pub fn lane_rect(&self, sequence: &Sequence, track_id: Id) -> Option<Rect> {
        let index = sequence.tracks.iter().position(|t| t.id == track_id)?;
        self.row_rects.iter().find(|(r, _, _)| r.track == index).map(|(_, lane, _)| *lane)
    }

    /// Un geste est en cours.
    pub fn busy(&self) -> bool {
        self.gesture.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        snapshot: &Snapshot,
        library: &LibraryPanel,
        keymap: &Keymap,
        playhead: &mut Time,
        tabs: &mut dyn FnMut(&mut egui::Ui),
    ) -> TimelineOutput {
        let t = |key| i18n::text(lang, key);
        let hint = |key, action| keymap.hint(lang, key, action);
        let project = &snapshot.project;
        let sequence = project.main();
        let mut out = TimelineOutput::default();
        // Des clips choisis ont pu disparaître (suppression, annulation).
        self.selection.retain(|id| edit::locate(sequence, *id).is_some());

        ui.horizontal(|ui| {
            // Les onglets du panneau du bas (Timeline, Terminal) tiennent lieu de titre.
            tabs(ui);
            ui.label(egui::RichText::new(&sequence.name).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("timeline.fit")).on_hover_text(hint("timeline.fit_hint", Action::ZoomFit)).clicked() {
                    self.fit(sequence);
                }
                if ui.button("+").on_hover_text(hint("timeline.zoom_in", Action::ZoomIn)).clicked() {
                    self.zoom(true);
                }
                if ui.button("-").on_hover_text(hint("timeline.zoom_out", Action::ZoomOut)).clicked() {
                    self.zoom(false);
                }
                ui.separator();
                ui.toggle_value(&mut self.magnet, t("timeline.magnet"))
                    .on_hover_text(hint("timeline.magnet_hint", Action::ToggleMagnet));
                if ui.button(t("timeline.split")).on_hover_text(hint("timeline.split_hint", Action::Split)).clicked() {
                    self.split(sequence, *playhead, &mut out);
                }
                ui.separator();
                if ui.button(t("timeline.add_audio")).clicked() {
                    out.batches.push(vec![edit::add_track_command(sequence, TrackKind::Audio)]);
                }
                if ui.button(t("timeline.add_video")).clicked() {
                    out.batches.push(vec![edit::add_track_command(sequence, TrackKind::Video)]);
                }
            });
        });
        ui.separator();
        if sequence.tracks.is_empty() {
            ui.label(egui::RichText::new(t("timeline.empty")).weak());
            return out;
        }

        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ruler = Rect::from_min_max(
            Pos2::new(rect.left() + HEADER_WIDTH, rect.top()),
            Pos2::new(rect.right(), rect.top() + RULER_HEIGHT),
        );
        let lanes = Rect::from_min_max(Pos2::new(ruler.left(), ruler.bottom()), rect.right_bottom());
        self.width = lanes.width();
        (self.ruler, self.lanes) = (ruler, lanes);
        let rows = rows(sequence);

        self.navigate(ui, &response, lanes, rows_height(&rows), sequence);
        self.layout(sequence, &rows, rect);
        self.interact(ui, &response, project, playhead, &mut out);
        self.drop_target(&response, project, lang, &mut out);
        // Le geste a pu changer le zoom ou le défilement : on remet en page.
        self.layout(sequence, &rows, rect);
        self.paint(ui, &response, rect, project, library, *playhead, lang);
        out
    }

    /// Zoom, défilements, ajustement initial, suivi de la tête de lecture.
    fn navigate(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        lanes: Rect,
        total_height: f32,
        sequence: &Sequence,
    ) {
        if !self.fitted && sequence.duration() > Time::ZERO && lanes.width() > 0.0 {
            self.view.fit(sequence.duration(), lanes.width());
            self.fitted = true;
        }
        if response.contains_pointer() {
            let (zoom, scroll, alt) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers.alt));
            if zoom != 1.0 {
                let anchor = response.hover_pos().map_or(lanes.width() / 2.0, |p| (p.x - lanes.left()).max(0.0));
                self.view.zoom(zoom, anchor);
            }
            if alt {
                self.scroll_y -= scroll.y + scroll.x;
            } else {
                // Molette vers le bas : plus loin dans le temps.
                self.view.scroll(-(scroll.x + scroll.y));
            }
        }
        self.scroll_y = self.scroll_y.clamp(0.0, (total_height - lanes.height()).max(0.0));
    }

    /// Place les pistes et les clips (sans aperçu de geste).
    fn layout(&mut self, sequence: &Sequence, rows: &[Row], rect: Rect) {
        let lanes = self.lanes;
        self.row_rects.clear();
        self.boxes.clear();
        for row in rows {
            let top = lanes.top() + row.top - self.scroll_y;
            let lane = Rect::from_min_max(Pos2::new(lanes.left(), top), Pos2::new(lanes.right(), top + row.height));
            let header =
                Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(lanes.left() - 1.0, top + row.height));
            self.row_rects.push((*row, lane, header));
            for clip in &sequence.tracks[row.track].clips {
                let rect = self.clip_area(lane, clip.start, clip.end());
                self.boxes.push(ClipBox { id: clip.id, track: row.track, rect });
            }
        }
    }

    fn clip_area(&self, lane: Rect, start: Time, end: Time) -> Rect {
        let from = self.lanes.left() + self.view.x(start);
        let to = self.lanes.left() + self.view.x(end);
        Rect::from_min_max(Pos2::new(from, lane.top() + 1.0), Pos2::new(to.max(from + 1.0), lane.bottom() - 1.0))
    }

    /// La ligne de piste (indice dans `row_rects`) sous l'ordonnée `y`, bornée aux pistes existantes.
    fn row_at(&self, y: f32) -> Option<usize> {
        if self.row_rects.is_empty() {
            return None;
        }
        let found = self.row_rects.iter().position(|(_, lane, _)| y < lane.bottom() + 1.0);
        Some(found.unwrap_or(self.row_rects.len() - 1))
    }

    fn hit(&self, pos: Pos2) -> Hit {
        if self.ruler.contains(pos) {
            return Hit::Ruler;
        }
        if pos.y < self.lanes.top() {
            return Hit::Nothing;
        }
        for (row, lane, header) in &self.row_rects {
            if header.contains(pos) {
                let (mute, lock) = header_buttons(*header);
                return match () {
                    _ if mute.contains(pos) => Hit::Mute(row.track),
                    _ if lock.contains(pos) => Hit::Lock(row.track),
                    _ => Hit::Nothing,
                };
            }
            if !lane.contains(pos) || !self.lanes.contains(pos) {
                continue;
            }
            if let Some(b) = self.boxes.iter().find(|b| b.track == row.track && b.rect.contains(pos)) {
                let grip = EDGE_PX.min(b.rect.width() / 4.0);
                let edge = if pos.x <= b.rect.left() + grip {
                    Some(Edge::Start)
                } else if pos.x >= b.rect.right() - grip {
                    Some(Edge::End)
                } else {
                    None
                };
                return Hit::Clip { id: b.id, track: b.track, edge };
            }
            return Hit::Lane;
        }
        Hit::Nothing
    }

    fn magnet<'a>(&self, targets: &'a [Time]) -> Option<(&'a [Time], Time)> {
        self.magnet.then(|| (targets, self.view.span(MAGNET_PX)))
    }

    /// Clics et glissés.
    fn interact(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        project: &Project,
        playhead: &mut Time,

        out: &mut TimelineOutput,
    ) {
        let sequence = project.main();
        let modifiers = ui.input(|i| i.modifiers);
        let adding = modifiers.shift || modifiers.command;
        let time_at = |view: &TimeView, x: f32, lanes: Rect| view.time((x - lanes.left()).max(0.0));

        if let Some(pos) = response.hover_pos() {
            let icon = match (&self.gesture, self.hit(pos)) {
                (Some(Gesture::Move { .. }), _) => CursorIcon::Grabbing,
                (Some(Gesture::Trim { .. }), _) | (None, Hit::Clip { edge: Some(_), .. }) => {
                    CursorIcon::ResizeHorizontal
                }
                (None, Hit::Clip { .. }) => CursorIcon::Grab,
                (None, Hit::Mute(_) | Hit::Lock(_)) => CursorIcon::PointingHand,
                _ => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
        }

        // Début d'un glissé : ce qui est sous le point de départ décide du geste.
        if response.drag_started() {
            let origin = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
            self.gesture = origin.and_then(|origin| match self.hit(origin) {
                Hit::Ruler => Some(Gesture::Scrub),
                Hit::Clip { id, track, edge } if !sequence.tracks[track].locked => {
                    if !self.selection.contains(&id) {
                        let group = edit::with_groups(sequence, [id]);
                        if adding {
                            self.selection.extend(group);
                        } else {
                            self.selection = group;
                        }
                    }
                    let clip = edit::locate(sequence, id)?.1;
                    Some(match edge {
                        Some(edge) => {
                            let at = if edge == Edge::Start { clip.start } else { clip.end() };
                            Gesture::Trim { clip: id, edge, at }
                        }
                        None => {
                            let unlocked =
                                |c: &Id| edit::locate(sequence, *c).is_some_and(|(t, _)| !sequence.tracks[t].locked);
                            let moving = self.selection.iter().copied().filter(unlocked).collect();
                            Gesture::Move { anchor: id, moving, origin, delta: Time::ZERO, track: None }
                        }
                    })
                }
                Hit::Lane => Some(Gesture::Marquee {
                    origin,
                    now: origin,
                    base: if adding { self.selection.clone() } else { BTreeSet::new() },
                }),
                _ => None,
            });
        }

        // Pendant le glissé : l'aperçu suit la souris.
        if let (true, Some(pos)) = (response.dragged(), response.interact_pointer_pos()) {
            let lanes = self.lanes;
            let mut gesture = self.gesture.take();
            match &mut gesture {
                Some(Gesture::Scrub) => {
                    let t = time_at(&self.view, pos.x, lanes);
                    *playhead = sequence.settings.fps.snap(t).clamp(Time::ZERO, sequence.duration());
                }
                Some(Gesture::Move { anchor, moving, origin, delta, track }) => {
                    let targets = edit::snap_targets(sequence, moving, *playhead);
                    let magnet = self.magnet.then(|| (targets.as_slice(), self.view.span(MAGNET_PX)));
                    *delta = edit::move_delta(sequence, moving, self.view.span(pos.x - origin.x), magnet);
                    // Changer de piste : seulement un clip (et ses liés) à la fois.
                    *track = None;
                    if edit::with_groups(sequence, [*anchor]) == *moving {
                        if let (Some(from), Some(to), Some((at, _))) =
                            (self.row_at(origin.y), self.row_at(pos.y), edit::locate(sequence, *anchor))
                        {
                            let order: Vec<usize> = self.row_rects.iter().map(|(r, _, _)| r.track).collect();
                            *track = edit::shifted_track(sequence, &order, at, to as i32 - from as i32);
                        }
                    }
                }
                Some(Gesture::Trim { clip, edge, at }) => {
                    let moving = BTreeSet::from([*clip]);
                    let targets = edit::snap_targets(sequence, &moving, *playhead);
                    let magnet = self.magnet.then(|| (targets.as_slice(), self.view.span(MAGNET_PX)));
                    let raw = time_at(&self.view, pos.x, lanes);
                    if let Some(t) = edit::trim_to(project, sequence, *clip, *edge, raw, magnet) {
                        *at = t;
                    }
                }
                Some(Gesture::Marquee { now, origin, base }) => {
                    *now = pos;
                    let area = Rect::from_two_pos(*origin, pos);
                    let inside = self.boxes.iter().filter(|b| b.rect.intersects(area)).map(|b| b.id);
                    let mut selection = base.clone();
                    selection.extend(edit::with_groups(sequence, inside));
                    self.selection = selection;
                }
                None => {}
            }
            self.gesture = gesture;
        }

        // Échap : le geste est abandonné, rien n'est envoyé.
        if self.gesture.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.gesture = None;
        }

        // Fin du glissé : le geste devient un lot de commandes.
        if response.drag_stopped() {
            match self.gesture.take() {
                Some(Gesture::Move { anchor, moving, delta, track, .. }) => {
                    let commands = edit::move_commands(sequence, &moving, anchor, delta, track);
                    if !commands.is_empty() {
                        out.batches.push(commands);
                    }
                }
                Some(Gesture::Trim { clip, edge, at }) => {
                    let unchanged = edit::locate(sequence, clip)
                        .is_some_and(|(_, c)| at == if edge == Edge::Start { c.start } else { c.end() });
                    if !unchanged {
                        out.batches.push(vec![edit::trim_command(clip, edge, at)]);
                    }
                }
                _ => {}
            }
        }

        // Un simple clic.
        if response.clicked() {
            let Some(pos) = response.interact_pointer_pos() else { return };
            match self.hit(pos) {
                Hit::Ruler => {
                    let t = time_at(&self.view, pos.x, self.lanes);
                    *playhead = sequence.settings.fps.snap(t).clamp(Time::ZERO, sequence.duration());
                }
                Hit::Mute(track) => {
                    let t = &sequence.tracks[track];
                    out.batches.push(vec![Command::SetTrackFlags {
                        track_id: t.id,
                        muted: Some(!t.muted),
                        locked: None,
                    }]);
                }
                Hit::Lock(track) => {
                    let t = &sequence.tracks[track];
                    out.batches.push(vec![Command::SetTrackFlags {
                        track_id: t.id,
                        muted: None,
                        locked: Some(!t.locked),
                    }]);
                }
                Hit::Clip { id, .. } => {
                    let group = edit::with_groups(sequence, [id]);
                    if modifiers.command {
                        if self.selection.contains(&id) {
                            self.selection.retain(|c| !group.contains(c));
                        } else {
                            self.selection.extend(group);
                        }
                    } else if modifiers.shift {
                        self.selection.extend(group);
                    } else {
                        self.selection = group;
                    }
                }
                Hit::Lane if !adding => self.selection.clear(),
                _ => {}
            }
        }
        if !response.is_pointer_button_down_on() && !response.drag_stopped() {
            // Un geste sans fin (fenêtre quittée bouton enfoncé) ne reste pas accroché.
            if matches!(self.gesture, Some(Gesture::Scrub | Gesture::Marquee { .. })) {
                self.gesture = None;
            }
        }
        if !matches!(self.gesture, Some(Gesture::Scrub)) && *playhead != self.last_playhead {
            self.view.reveal(*playhead, self.lanes.width());
        }
        self.last_playhead = *playhead;
    }

    fn split(&mut self, sequence: &Sequence, playhead: Time, out: &mut TimelineOutput) {
        let commands = edit::split_commands(sequence, &self.selection, playhead);
        if !commands.is_empty() {
            out.batches.push(commands);
        }
    }

    /// Couper à la tête de lecture : les clips choisis, ou tous ceux des
    /// pistes non verrouillées sans choix.
    pub fn split_commands(&self, sequence: &Sequence, playhead: Time) -> Vec<Command> {
        edit::split_commands(sequence, &self.selection, playhead)
    }

    /// L'arrêt sur image à la tête de lecture (voir `edit::freeze_command`).
    pub fn freeze_command(&self, sequence: &Sequence, playhead: Time) -> Option<Command> {
        edit::freeze_command(sequence, &self.selection, playhead)
    }

    /// Supprimer les clips choisis, en refermant le trou ou non.
    pub fn delete_commands(&self, sequence: &Sequence, ripple: bool) -> Vec<Command> {
        if self.selection.is_empty() {
            return Vec::new();
        }
        edit::delete_commands(sequence, &self.selection, ripple)
    }

    pub fn select_all(&mut self, sequence: &Sequence) {
        self.selection = sequence.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    }

    /// Échap : abandonne le geste en cours, sinon vide le choix.
    pub fn escape(&mut self) {
        if self.gesture.is_some() {
            self.gesture = None;
        } else {
            self.selection.clear();
        }
    }

    /// Zoom autour du milieu de la zone des pistes.
    pub fn zoom(&mut self, zoom_in: bool) {
        let factor = if zoom_in { ZOOM_STEP } else { 1.0 / ZOOM_STEP };
        self.view.zoom(factor, self.width / 2.0);
    }

    /// Toute la séquence dans la largeur.
    pub fn fit(&mut self, sequence: &Sequence) {
        self.view.fit(sequence.duration(), self.width);
    }

    /// Un média glissé depuis la bibliothèque : aperçu au survol, clip au lâcher.
    fn drop_target(&mut self, response: &egui::Response, project: &Project, lang: Lang, out: &mut TimelineOutput) {
        let sequence = project.main();
        self.drop_preview = None;
        // Pendant un glisser-déposer, egui ne tient pas la zone pour « survolée » :
        // on lit la souris directement.
        let pointer = response.ctx.input(|i| i.pointer.latest_pos());
        let Some(pos) = pointer.filter(|p| self.lanes.contains(*p)) else { return };
        let payload = response.dnd_hover_payload::<MediaDrag>();
        let released = response.dnd_release_payload::<MediaDrag>();
        let Some(MediaDrag(media_id)) = payload.as_deref().or(released.as_deref()).copied() else { return };
        let Some(row) = self.row_at(pos.y).map(|r| self.row_rects[r].0) else { return };
        let duration = edit::drop_duration(project, media_id);
        let raw = self.view.time((pos.x - self.lanes.left()).max(0.0));
        let targets = edit::snap_targets(sequence, &BTreeSet::new(), self.last_playhead);
        let mut start = sequence.settings.fps.snap(raw);
        if let Some(shift) =
            self.magnet(&targets).and_then(|(t, th)| edit::snap_shift(&[start, start + duration], t, th))
        {
            start = (start + shift).max(Time::ZERO);
        }
        let command = edit::drop_command(project, sequence, media_id, row.track, start);
        self.drop_preview = Some((row.track, start, start + duration, command.is_some()));
        if released.is_some() {
            self.drop_preview = None;
            match command {
                Some(command) => out.batches.push(vec![command]),
                None => out.message = Some(i18n::text(lang, "timeline.wrong_track").to_owned()),
            }
        }
    }

    /// Où dessiner le clip `clip` de la piste `track` pendant le geste en cours.
    fn placement(&self, sequence: &Sequence, clip: &Clip, track: usize) -> (usize, Time, Time) {
        match &self.gesture {
            Some(Gesture::Move { anchor, moving, delta, track: target, .. }) if moving.contains(&clip.id) => {
                let row = if clip.id == *anchor { target.unwrap_or(track) } else { track };
                (row, clip.start + *delta, clip.end() + *delta)
            }
            Some(Gesture::Trim { clip: trimmed, edge, at }) if edit::group(sequence, *trimmed).contains(&clip.id) => {
                let Some((_, original)) = edit::locate(sequence, *trimmed) else {
                    return (track, clip.start, clip.end());
                };
                match edge {
                    Edge::Start => (track, clip.start + (*at - original.start), clip.end()),
                    Edge::End => (track, clip.start, clip.end() + (*at - original.end())),
                }
            }
            _ => (track, clip.start, clip.end()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        project: &Project,
        library: &LibraryPanel,
        playhead: Time,
        lang: Lang,
    ) {
        let t = |key| i18n::text(lang, key);
        let sequence = project.main();
        let (ruler, lanes) = (self.ruler, self.lanes);
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals().clone();
        painter.rect_filled(lanes, 0.0, visuals.extreme_bg_color);
        painter.rect_filled(
            Rect::from_min_max(rect.min, Pos2::new(lanes.left(), ruler.bottom())),
            0.0,
            visuals.panel_fill,
        );
        let mut hover = None;
        let pointer = response.hover_pos();
        let lane_of = |track: usize| self.row_rects.iter().find(|(r, _, _)| r.track == track).map(|(_, lane, _)| *lane);

        for (row, lane, header) in &self.row_rects {
            if lane.bottom() < lanes.top() || lane.top() > lanes.bottom() {
                continue;
            }
            let track = &sequence.tracks[row.track];
            painter.with_clip_rect(lanes).rect_filled(*lane, 0.0, visuals.faint_bg_color.gamma_multiply(0.6));
            let headers =
                Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), Pos2::new(lanes.left(), rect.bottom()));
            self.track_header(&painter.with_clip_rect(headers), *header, track, lang, &visuals, pointer);
            if track.locked {
                hatch(&painter.with_clip_rect(lane.intersect(lanes)), *lane, Color32::from_white_alpha(10));
            }
        }

        // Les clips immobiles d'abord, ceux du geste par-dessus.
        let mut later = Vec::new();
        for (ti, track) in sequence.tracks.iter().enumerate() {
            for clip in &track.clips {
                let (row, start, end) = self.placement(sequence, clip, ti);
                let Some(lane) = lane_of(row) else { continue };
                let area = self.clip_area(lane, start, end);
                if area.right() < lanes.left()
                    || area.left() > lanes.right()
                    || area.bottom() < lanes.top()
                    || area.top() > lanes.bottom()
                {
                    continue;
                }
                let active = (row, start, end) != (ti, clip.start, clip.end());
                if active {
                    later.push((clip, track, area));
                    continue;
                }
                self.clip(
                    &painter.with_clip_rect(area.intersect(lanes)),
                    area,
                    lanes,
                    clip,
                    track.kind,
                    project,
                    library,
                    lang,
                    track.muted,
                );
                if pointer.is_some_and(|p| area.intersect(lanes).contains(p)) && self.gesture.is_none() {
                    hover = Some(clip_details(project, sequence, clip, lang));
                }
            }
            if let Some(lane) = lane_of(ti) {
                for transition in &track.transitions {
                    let Some(left) = track.clips.iter().find(|c| c.id == transition.left) else { continue };
                    let cut = left.end();
                    let from = lanes.left() + self.view.x(cut - transition.before());
                    let to = lanes.left() + self.view.x(cut + transition.after());
                    let area = Rect::from_min_max(
                        Pos2::new(from, lane.top() + LABEL_HEIGHT),
                        Pos2::new(to.max(from + 4.0), lane.bottom() - 3.0),
                    );
                    let p = painter.with_clip_rect(lanes);
                    p.rect(
                        area,
                        3.0,
                        Color32::from_white_alpha(46),
                        Stroke::new(1.0, Color32::from_white_alpha(170)),
                        egui::StrokeKind::Inside,
                    );
                    let stroke = Stroke::new(1.0, Color32::from_white_alpha(150));
                    p.line_segment([area.left_top(), area.right_bottom()], stroke);
                    p.line_segment([area.left_bottom(), area.right_top()], stroke);
                    if pointer.is_some_and(|p| area.contains(p)) && self.gesture.is_none() {
                        let duration = timecode(transition.duration, sequence.settings.fps);
                        hover = Some(format!(
                            "{} : {}\n{} {duration}",
                            t("timeline.transition"),
                            transition.kind,
                            t("clip.duration")
                        ));
                    }
                }
            }
        }
        for (clip, track, area) in later {
            self.clip(
                &painter.with_clip_rect(area.intersect(lanes)),
                area,
                lanes,
                clip,
                track.kind,
                project,
                library,
                lang,
                track.muted,
            );
        }
        // Choix : un contour à l'accent.
        for b in self.boxes.iter().filter(|b| self.selection.contains(&b.id)) {
            let Some((ti, clip)) = edit::locate(sequence, b.id) else { continue };
            let (row, start, end) = self.placement(sequence, clip, ti);
            let Some(lane) = lane_of(row) else { continue };
            let area = self.clip_area(lane, start, end);
            painter.with_clip_rect(lanes).rect_stroke(
                area,
                3.0,
                Stroke::new(2.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if let Some((track, start, end, valid)) = self.drop_preview {
            if let Some(lane) = lane_of(track) {
                let area = self.clip_area(lane, start, end);
                let color = if valid { theme::ACCENT } else { theme::MISSING };
                let p = painter.with_clip_rect(lanes);
                p.rect(area, 3.0, color.gamma_multiply(0.25), Stroke::new(1.5, color), egui::StrokeKind::Inside);
            }
        }
        if let Some(Gesture::Marquee { origin, now, .. }) = &self.gesture {
            let area = Rect::from_two_pos(*origin, *now);
            let p = painter.with_clip_rect(lanes);
            p.rect(
                area,
                0.0,
                theme::ACCENT.gamma_multiply(0.12),
                Stroke::new(1.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
        }

        self.ruler(&painter.with_clip_rect(ruler), ruler, sequence, &visuals);
        for marker in &sequence.markers {
            let x = ruler.left() + self.view.x(marker.time);
            let width = self.view.x(marker.time + marker.duration) - self.view.x(marker.time);
            let flag = Rect::from_min_size(Pos2::new(x, ruler.bottom() - 9.0), egui::vec2(width.max(8.0), 7.0));
            if flag.right() < ruler.left() || flag.left() > ruler.right() {
                continue;
            }
            painter.with_clip_rect(ruler).rect_filled(flag, 2.0, marker_color(marker.color));
            if pointer.is_some_and(|p| flag.expand(2.0).contains(p)) {
                hover = Some(marker_text(marker, sequence));
            }
        }

        // Fin de la séquence, puis tête de lecture par-dessus tout.
        let end = lanes.left() + self.view.x(sequence.duration());
        if (lanes.left()..=lanes.right()).contains(&end) {
            painter.vline(end, lanes.y_range(), Stroke::new(1.0, Color32::from_white_alpha(40)));
        }
        let x = lanes.left() + self.view.x(playhead);
        if (lanes.left() - 6.0..=lanes.right() + 6.0).contains(&x) {
            let p = painter.with_clip_rect(Rect::from_min_max(ruler.left_top(), rect.right_bottom()));
            p.vline(x, ruler.top()..=rect.bottom(), Stroke::new(1.5, theme::ACCENT));
            let head = vec![
                Pos2::new(x - 6.0, ruler.top() + 12.0),
                Pos2::new(x + 6.0, ruler.top() + 12.0),
                Pos2::new(x, ruler.top() + 20.0),
            ];
            p.add(Shape::convex_polygon(head, theme::ACCENT, Stroke::NONE));
        }
        // Barre de défilement des pistes, s'il y en a plus que de place.
        let total = self.row_rects.last().map_or(0.0, |(r, _, _)| r.top + r.height);
        if total > lanes.height() {
            let ratio = lanes.height() / total;
            let top = lanes.top() + self.scroll_y * ratio;
            let bar = Rect::from_min_size(Pos2::new(lanes.right() - 4.0, top), egui::vec2(3.0, lanes.height() * ratio));
            painter.rect_filled(bar, 1.5, Color32::from_white_alpha(60));
        }
        if let Some(pos) = pointer {
            match self.hit(pos) {
                Hit::Mute(_) => hover = Some(t("track.mute_hint").to_owned()),
                Hit::Lock(_) => hover = Some(t("track.lock_hint").to_owned()),
                _ => {}
            }
        }
        if let Some(text) = hover {
            response.clone().on_hover_text_at_pointer(text);
        }
    }

    fn ruler(&self, painter: &egui::Painter, ruler: Rect, sequence: &Sequence, visuals: &egui::Visuals) {
        painter.rect_filled(ruler, 0.0, visuals.panel_fill);
        painter.hline(
            ruler.x_range(),
            ruler.bottom() - 0.5,
            Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
        );
        let fps = sequence.settings.fps;
        let (major, minor) = ruler_steps(fps, self.view.px_per_sec, MAJOR_MIN_PX);
        let (from, to) = (self.view.left, self.view.time(ruler.width()));
        let tick = visuals.weak_text_color();
        if let Some(minor) = minor {
            for t in ticks(minor, from, to) {
                let x = ruler.left() + self.view.x(t);
                painter.vline(x, ruler.bottom() - 5.0..=ruler.bottom(), Stroke::new(1.0, tick.gamma_multiply(0.6)));
            }
        }
        for t in ticks(major, from, to) {
            let x = ruler.left() + self.view.x(t);
            painter.vline(x, ruler.bottom() - 12.0..=ruler.bottom(), Stroke::new(1.0, tick));
            painter.text(
                Pos2::new(x + 3.0, ruler.top() + 2.0),
                Align2::LEFT_TOP,
                timecode(t, fps),
                FontId::monospace(10.0),
                tick,
            );
        }
    }

    fn track_header(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        track: &kino_core::Track,
        lang: Lang,
        visuals: &egui::Visuals,
        pointer: Option<Pos2>,
    ) {
        painter.rect_filled(rect, 0.0, visuals.faint_bg_color);
        let kind = match track.kind {
            TrackKind::Video => i18n::text(lang, "track.video"),
            TrackKind::Audio => i18n::text(lang, "track.audio"),
        };
        let text = visuals.text_color();
        painter.text(
            rect.left_top() + egui::vec2(8.0, 6.0),
            Align2::LEFT_TOP,
            &track.name,
            FontId::proportional(13.0),
            text,
        );
        painter.text(
            rect.left_top() + egui::vec2(8.0, 24.0),
            Align2::LEFT_TOP,
            kind,
            FontId::proportional(10.0),
            visuals.weak_text_color(),
        );
        // Muet et verrouillé : deux boutons à droite, pleins quand ils sont actifs.
        let (mute, lock) = header_buttons(rect);
        for (button, on) in [(mute, track.muted), (lock, track.locked)] {
            let hovered = pointer.is_some_and(|p| button.contains(p));
            let (fill, ink) = match (on, hovered) {
                (true, _) => (theme::ACCENT, Color32::BLACK),
                (false, true) => (visuals.widgets.hovered.bg_fill, visuals.strong_text_color()),
                (false, false) => (Color32::TRANSPARENT, visuals.weak_text_color()),
            };
            painter.rect(
                button,
                3.0,
                fill,
                Stroke::new(1.0, if on { theme::ACCENT } else { ink.gamma_multiply(0.6) }),
                egui::StrokeKind::Inside,
            );
            if button == mute {
                painter.text(button.center(), Align2::CENTER_CENTER, "M", FontId::proportional(10.0), ink);
            } else {
                padlock(painter, button.center(), ink);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clip(
        &self,
        painter: &egui::Painter,
        area: Rect,
        lanes: Rect,
        clip: &Clip,
        kind: TrackKind,
        project: &Project,
        library: &LibraryPanel,
        lang: Lang,
        muted: bool,
    ) {
        let media = clip.source.media_id().and_then(|id| project.media(id));
        let missing = media.is_some_and(|m| library.status(&m.path) == Some(FileStatus::Missing));
        let fade = |c: Color32| if muted { c.gamma_multiply(0.45) } else { c };
        let base = if missing { theme::MISSING.gamma_multiply(0.55) } else { clip_color(clip, kind, project) };
        painter.rect_filled(area, 3.0, fade(base));
        let band = Rect::from_min_max(area.min, Pos2::new(area.right(), area.top() + LABEL_HEIGHT));
        painter.rect_filled(
            band,
            egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 },
            fade(Color32::from_black_alpha(70)),
        );
        let body = Rect::from_min_max(Pos2::new(area.left(), band.bottom()), area.max);

        // Une couleur unie montre sa couleur sous le nom.
        if let (Source::Generator(Generator::Solid), Some(Value::Color(c))) =
            (clip.source, clip.prop("color", Time::ZERO))
        {
            let swatch = Color32::from_rgb(
                (c.r.clamp(0.0, 1.0) * 255.0) as u8,
                (c.g.clamp(0.0, 1.0) * 255.0) as u8,
                (c.b.clamp(0.0, 1.0) * 255.0) as u8,
            );
            painter.rect_filled(body.shrink(3.0), 2.0, fade(swatch));
        }
        // La vignette au début du clip (visible même si ce début sort de la vue).
        let mut text_left = area.left();
        if let Some(thumb) = media.filter(|_| kind == TrackKind::Video).and_then(|m| library.thumbnail(&m.path)) {
            let size = thumb.size_vec2();
            let height = body.height() - 4.0;
            let width = (size.x / size.y.max(1.0) * height).min(area.width() - 4.0);
            if width > 12.0 {
                let left = area.left().max(lanes.left()).min(area.right() - width - 2.0);
                let rect = Rect::from_min_size(Pos2::new(left + 2.0, body.top() + 2.0), egui::vec2(width, height));
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(thumb.id(), rect, uv, if muted { Color32::from_gray(110) } else { Color32::WHITE });
            }
        }
        if kind == TrackKind::Audio {
            if let Some(peaks) = media.and_then(|m| library.waveform(&m.path)) {
                let wave = fade(Color32::from_rgb(150, 220, 180));
                let mid = body.center().y;
                let half = body.height() / 2.0 - 2.0;
                let (x0, x1) = (body.left().max(lanes.left()).floor(), body.right().min(lanes.right()).ceil());
                let pixel = self.view.span(1.0);
                let mut x = x0;
                while x < x1 {
                    let offset = self.view.time(x - lanes.left()) - clip.start;
                    let amp = peaks.max(clip.source_time(offset), clip.source_time(offset + pixel)) * half;
                    if amp >= 0.5 {
                        painter.rect_filled(Rect::from_x_y_ranges(x..=x + 1.0, mid - amp..=mid + amp), 0.0, wave);
                    }
                    x += 1.0;
                }
            }
        }
        // Le nom reste lisible quand le début du clip sort de la vue.
        text_left = text_left.max(lanes.left());
        let mut label = clip_name(project, clip, lang);
        if clip.speed != Speed::NORMAL {
            label.push_str(&format!("  ×{}", format!("{:.2}", clip.speed.ratio()).replace('.', ",")));
        }
        if !clip.effects.is_empty() {
            label.push_str(&format!("  fx {}", clip.effects.len()));
        }
        if clip.link.is_some() {
            label.push_str(&format!("  {}", i18n::text(lang, "clip.linked_badge")));
        }
        painter.text(
            Pos2::new(text_left + 5.0, band.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.0),
            fade(Color32::from_gray(235)),
        );
        for marker in &clip.markers {
            let x = lanes.left() + self.view.x(clip.start + marker.time);
            let tip =
                vec![Pos2::new(x - 4.0, area.top()), Pos2::new(x + 4.0, area.top()), Pos2::new(x, area.top() + 6.0)];
            painter.add(Shape::convex_polygon(tip, marker_color(marker.color), Stroke::NONE));
        }
        painter.rect_stroke(area, 3.0, Stroke::new(1.0, Color32::from_black_alpha(140)), egui::StrokeKind::Inside);
    }
}

fn hatch(painter: &egui::Painter, rect: Rect, color: Color32) {
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.bottom()), Pos2::new(x + rect.height(), rect.top())],
            Stroke::new(1.0, color),
        );
        x += 8.0;
    }
}

fn clip_color(clip: &Clip, kind: TrackKind, project: &Project) -> Color32 {
    match clip.source {
        Source::Media(id) => match project.media(id).map(|m| m.kind) {
            Some(kino_core::MediaKind::Image) => Color32::from_rgb(112, 84, 146),
            _ if kind == TrackKind::Audio => Color32::from_rgb(46, 110, 82),
            _ => Color32::from_rgb(54, 92, 138),
        },
        Source::Sequence(_) => Color32::from_rgb(138, 108, 50),
        Source::Generator(Generator::Solid) => Color32::from_rgb(78, 80, 88),
        Source::Generator(Generator::Text) => Color32::from_rgb(126, 92, 64),
        Source::Generator(Generator::Adjustment) => Color32::from_rgb(92, 96, 112),
    }
}

/// Le nom d'un clip : son fichier, sa séquence, ou son générateur (le texte
/// d'un titre).
pub fn clip_name(project: &Project, clip: &Clip, lang: Lang) -> String {
    match clip.source {
        Source::Media(id) => match project.media(id) {
            Some(m) => {
                Path::new(&m.path).file_name().map_or_else(|| m.path.clone(), |n| n.to_string_lossy().into_owned())
            }
            None => "?".into(),
        },
        Source::Sequence(id) => project.sequence(id).map_or_else(|| "?".into(), |s| s.name.clone()),
        Source::Generator(Generator::Solid) => i18n::text(lang, "gen.solid").into(),
        Source::Generator(Generator::Adjustment) => i18n::text(lang, "gen.adjustment").into(),
        Source::Generator(Generator::Text) => match clip.prop("text", Time::ZERO) {
            Some(Value::Text(text)) if !text.trim().is_empty() => text.lines().next().unwrap_or_default().to_owned(),
            _ => i18n::text(lang, "gen.text").into(),
        },
    }
}

/// L'infobulle d'un clip.
fn clip_details(project: &Project, sequence: &Sequence, clip: &Clip, lang: Lang) -> String {
    let t = |key| i18n::text(lang, key);
    let fps = sequence.settings.fps;
    let mut lines = vec![
        clip_name(project, clip, lang),
        format!("{} {}", t("clip.start"), timecode(clip.start, fps)),
        format!("{} {}", t("clip.duration"), timecode(clip.duration, fps)),
    ];
    if clip.source_in != Time::ZERO {
        lines.push(format!("{} {}", t("clip.source_in"), timecode(clip.source_in, fps)));
    }
    if clip.speed != Speed::NORMAL {
        lines.push(format!("{} ×{:.2}", t("clip.speed"), clip.speed.ratio()));
    }
    if !clip.effects.is_empty() {
        let names: Vec<_> = clip.effects.iter().map(|e| e.kind.as_str()).collect();
        lines.push(format!("{} {}", t("clip.effects"), names.join(", ")));
    }
    if clip.link.is_some() {
        lines.push(t("clip.linked").to_owned());
    }
    lines.join("\n")
}

fn marker_text(marker: &Marker, sequence: &Sequence) -> String {
    let mut text = format!("{} {}", timecode(marker.time, sequence.settings.fps), marker.name);
    if !marker.note.is_empty() {
        text.push('\n');
        text.push_str(&marker.note);
    }
    text
}

pub fn marker_color(color: MarkerColor) -> Color32 {
    match color {
        MarkerColor::Blue => Color32::from_rgb(76, 142, 236),
        MarkerColor::Red => Color32::from_rgb(226, 84, 76),
        MarkerColor::Orange => Color32::from_rgb(236, 146, 56),
        MarkerColor::Yellow => Color32::from_rgb(230, 204, 70),
        MarkerColor::Green => Color32::from_rgb(92, 190, 104),
        MarkerColor::Purple => Color32::from_rgb(160, 110, 220),
        MarkerColor::White => Color32::from_gray(230),
    }
}

/// Les boutons « muet » et « verrouillé » d'un en-tête de piste.
fn header_buttons(header: Rect) -> (Rect, Rect) {
    let size = egui::vec2(18.0, 16.0);
    let lock = Rect::from_min_size(Pos2::new(header.right() - 6.0 - size.x, header.top() + 6.0), size);
    let mute = lock.translate(egui::vec2(-(size.x + 4.0), 0.0));
    (mute, lock)
}

/// Un cadenas de 10 points de haut.
fn padlock(painter: &egui::Painter, center: Pos2, color: Color32) {
    let body = Rect::from_center_size(center + egui::vec2(0.0, 2.0), egui::vec2(9.0, 6.0));
    painter.rect_filled(body, 1.0, color);
    let top = body.top();
    let arch: Vec<Pos2> = (0..=8)
        .map(|i| {
            let a = std::f32::consts::PI * i as f32 / 8.0;
            Pos2::new(center.x - 3.0 * a.cos(), top - 3.5 * a.sin())
        })
        .collect();
    painter.add(Shape::line(arch, Stroke::new(1.3, color)));
}
