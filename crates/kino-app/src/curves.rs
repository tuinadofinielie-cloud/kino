//! L'éditeur de courbes : l'animation d'une propriété du clip choisi, en
//! courbe (temps en abscisse, valeur en ordonnée). On glisse une clé dans le
//! temps et en valeur, on tire les poignées de Bézier de la transition qui
//! part d'une clé, on choisit cette transition dans une liste, on ajoute une
//! clé d'un double-clic et on en retire une. Chaque geste envoie une seule
//! commande (`SetClipAnimation`) à la fin : un geste = un seul Ctrl+Z.
//!
//! Le haut de ce fichier est le calcul (testé seul) ; la fenêtre est en bas.
//! Un point (position, échelle) a deux courbes, x et y ; une couleur quatre,
//! r, g, b et a. On édite celle qu'on a choisie, les autres restent en pâle.

use crate::i18n::{self, Lang};
use crate::inspector::prop_key;
use crate::theme;
use crate::timeline_edit as edit;
use crate::timeline_ui::clip_name;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke};
use kino_core::{Clip, Color, Command, Fps, Id, Interp, Keyframe, Param, Point, Time, Value};
use kino_session::Snapshot;
use std::collections::BTreeSet;

/// Les noms des composantes d'une valeur (clés de traduction).
pub fn channels(value: &Value) -> &'static [&'static str] {
    match value {
        Value::Point(_) => &["curves.x", "curves.y"],
        Value::Color(_) => &["curves.r", "curves.g", "curves.b", "curves.a"],
        _ => &["curves.value"],
    }
}

/// La composante `c` d'une valeur (0 pour ce qui ne s'anime pas).
pub fn component(value: &Value, c: usize) -> f64 {
    match value {
        Value::Number(n) => *n,
        Value::Point(p) => [p.x, p.y][c.min(1)],
        Value::Color(k) => [k.r, k.g, k.b, k.a][c.min(3)],
        _ => 0.0,
    }
}

/// La valeur avec sa composante `c` changée. Une couleur reste une couleur
/// possible (composantes positives, alpha de 0 à 1).
pub fn with_component(value: &Value, c: usize, x: f64) -> Value {
    match value {
        Value::Number(_) => Value::Number(x),
        Value::Point(p) => {
            let mut p = *p;
            if c == 0 {
                p.x = x
            } else {
                p.y = x
            }
            Value::Point(Point { x: p.x, y: p.y })
        }
        Value::Color(k) => {
            let mut parts = [k.r, k.g, k.b, k.a];
            parts[c.min(3)] = if c >= 3 { x.clamp(0.0, 1.0) } else { x.max(0.0) };
            Value::Color(Color { r: parts[0], g: parts[1], b: parts[2], a: parts[3] })
        }
        other => other.clone(),
    }
}

/// Ce que montre le graphique : de `t0` à `t1` secondes, de `v0` à `v1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub t0: f64,
    pub t1: f64,
    pub v0: f64,
    pub v1: f64,
}

impl View {
    /// Tout le clip, et toute la courbe de la composante `c`, avec un peu de
    /// marge tout autour (les clés du bord restent faciles à attraper).
    pub fn fit(keys: &[Keyframe], c: usize, duration: f64) -> View {
        let duration = duration.max(1e-6);
        let param = Param::Animated(keys.to_vec());
        let samples = (0..=200).map(|i| component(&param.sample(Time::from_secs(duration * i as f64 / 200.0)), c));
        let values = samples.chain(keys.iter().map(|k| component(&k.value, c)));
        let (lo, hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let (lo, hi) = if !lo.is_finite() {
            (0.0, 1.0)
        } else if hi - lo < 1e-9 {
            // Une courbe plate : une unité autour (ou un dixième de la valeur, si elle est grande).
            let pad = (lo.abs() * 0.1).max(1.0);
            (lo - pad, hi + pad)
        } else {
            (lo, hi)
        };
        let margin = (hi - lo) * 0.12;
        let pad = duration * 0.03;
        View { t0: -pad, t1: duration + pad, v0: lo - margin, v1: hi + margin }
    }

    pub fn to_screen(&self, rect: Rect, t: f64, v: f64) -> Pos2 {
        let x = rect.left() + ((t - self.t0) / (self.t1 - self.t0)) as f32 * rect.width();
        let y = rect.bottom() - ((v - self.v0) / (self.v1 - self.v0)) as f32 * rect.height();
        Pos2::new(x, y)
    }

    pub fn from_screen(&self, rect: Rect, p: Pos2) -> (f64, f64) {
        let t = self.t0 + ((p.x - rect.left()) / rect.width()) as f64 * (self.t1 - self.t0);
        let v = self.v0 + ((rect.bottom() - p.y) / rect.height()) as f64 * (self.v1 - self.v0);
        (t, v)
    }
}

/// La clé `i` amenée à `time` (alignée sur les images, sans passer ses
/// voisines ni sortir du clip), sa composante `c` à `value`.
pub fn move_key(
    keys: &[Keyframe],
    i: usize,
    time: Time,
    c: usize,
    value: f64,
    fps: Fps,
    duration: Time,
) -> Vec<Keyframe> {
    let mut out = keys.to_vec();
    let lo = if i > 0 { keys[i - 1].time + fps.frame() } else { Time::ZERO };
    let hi = if i + 1 < keys.len() { keys[i + 1].time - fps.frame() } else { fps.snap_down(duration) };
    if lo <= hi {
        out[i].time = fps.snap(time).clamp(lo, hi);
    }
    out[i].value = with_component(&keys[i].value, c, value);
    out
}

/// Les deux poignées de la transition qui part de la clé `i`, en fractions
/// du segment (x du temps, y de la valeur) ; `None` pour la dernière clé ou
/// un maintien.
pub fn handles(keys: &[Keyframe], i: usize) -> Option<[(f64, f64); 2]> {
    if i + 1 >= keys.len() {
        return None;
    }
    let [x1, y1, x2, y2] = keys[i].interp.bezier()?;
    Some([(x1, y1), (x2, y2)])
}

/// La poignée `which` (0 : celle de la clé `i`, 1 : celle de la suivante)
/// amenée à (x, y) ; la transition devient une courbe de Bézier.
pub fn set_handle(keys: &[Keyframe], i: usize, which: usize, x: f64, y: f64) -> Vec<Keyframe> {
    let mut out = keys.to_vec();
    let mut b = keys[i].interp.bezier().unwrap_or([1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0]);
    b[which * 2] = x.clamp(0.0, 1.0);
    b[which * 2 + 1] = if y.is_finite() { y } else { b[which * 2 + 1] };
    out[i].interp = Interp::Bezier(b);
    out
}

/// Une clé de plus à `time`, sur la courbe (la valeur ne change pas), avec la
/// transition de la clé d'avant. Rien si une clé est déjà à cette image.
pub fn add_key(keys: &[Keyframe], time: Time, fps: Fps, duration: Time) -> Option<Vec<Keyframe>> {
    let time = fps.snap(time).clamp(Time::ZERO, fps.snap_down(duration));
    if keys.iter().any(|k| k.time == time) {
        return None;
    }
    let value = Param::Animated(keys.to_vec()).sample(time);
    let interp = keys.iter().rev().find(|k| k.time < time).map_or(Interp::Linear, |k| k.interp);
    let mut out = keys.to_vec();
    let at = out.partition_point(|k| k.time < time);
    out.insert(at, Keyframe { time, value, interp });
    Some(out)
}

/// La commande qui retire la clé `i` : la dernière laisse sa valeur, fixe.
pub fn remove_key(clip_id: Id, prop: &str, keys: &[Keyframe], i: usize) -> Command {
    if keys.len() <= 1 {
        let value = keys.first().map_or(Value::Number(0.0), |k| k.value.clone());
        return Command::SetClipProp { clip_id, name: prop.into(), value };
    }
    let mut out = keys.to_vec();
    out.remove(i);
    Command::SetClipAnimation { clip_id, prop: prop.into(), keys: out }
}

/// Les transitions proposées dans la liste, avec leur clé de traduction.
pub const INTERPS: &[(Interp, &str)] = &[
    (Interp::Hold, "interp.hold"),
    (Interp::Linear, "interp.linear"),
    (Interp::Smooth, "interp.smooth"),
    (Interp::EaseIn, "interp.ease_in"),
    (Interp::EaseOut, "interp.ease_out"),
    (Interp::EaseInOut, "interp.ease_in_out"),
    (Interp::BackOut, "interp.back_out"),
];

pub fn interp_key(interp: Interp) -> &'static str {
    INTERPS.iter().find(|(i, _)| *i == interp).map_or("interp.bezier", |(_, k)| k)
}

/// Un geste en cours : les clés telles qu'elles seront à la fin.
struct Drag {
    keys: Vec<Keyframe>,
    view: View,
}

#[derive(Default)]
pub struct CurvesWindow {
    pub open: bool,
    /// La propriété montrée (la première animée si `None` ou plus animée).
    pub prop: Option<String>,
    /// La composante éditée (x ou y d'un point…).
    pub channel: usize,
    /// La clé choisie (son rang).
    pub selected: Option<usize>,
    drag: Option<Drag>,
    /// Les clés envoyées, montrées jusqu'à l'instantané suivant.
    sent: Option<(u64, Vec<Keyframe>)>,
    clip: Option<Id>,
}

impl CurvesWindow {
    /// Le clip dont on montre les courbes : le premier choisi.
    fn clip<'a>(snapshot: &'a Snapshot, selection: &BTreeSet<Id>) -> Option<&'a Clip> {
        let sequence = snapshot.project.main();
        selection.iter().find_map(|id| edit::locate(sequence, *id)).map(|(_, clip)| clip)
    }

    /// Une image de la fenêtre ; renvoie le lot de commandes d'un geste fini.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        snapshot: &Snapshot,
        selection: &BTreeSet<Id>,
        playhead: Time,
    ) -> Option<Vec<Command>> {
        if !self.open {
            return None;
        }
        let t = |key| i18n::text(lang, key);
        let mut open = self.open;
        let mut out = None;
        egui::Window::new(t("curves.title"))
            .id(egui::Id::unique("fenetre-courbes"))
            .open(&mut open)
            .default_size([640.0, 440.0])
            .collapsible(false)
            .show(ctx, |ui| out = self.contents(ui, lang, snapshot, selection, playhead));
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
    ) -> Option<Vec<Command>> {
        let t = |key| i18n::text(lang, key);
        let Some(clip) = Self::clip(snapshot, selection) else {
            ui.label(egui::RichText::new(t("curves.no_clip")).weak());
            return None;
        };
        if self.clip != Some(clip.id) {
            self.clip = Some(clip.id);
            self.selected = None;
            self.drag = None;
        }
        let animated: Vec<&str> = clip
            .props
            .iter()
            .filter(|(_, p)| matches!(p, Param::Animated(keys) if !keys.is_empty()))
            .map(|(name, _)| name.as_str())
            .collect();
        ui.label(egui::RichText::new(clip_name(&snapshot.project, clip, lang)).strong());
        let Some(&first) = animated.first() else {
            ui.label(egui::RichText::new(t("curves.no_animation")).weak());
            return None;
        };
        let prop = match &self.prop {
            Some(p) if animated.contains(&p.as_str()) => p.clone(),
            _ => first.to_owned(),
        };
        let Some(Param::Animated(stored)) = clip.props.get(&prop) else { return None };
        let fps = snapshot.project.main().settings.fps;

        // La propriété et la composante.
        ui.horizontal(|ui| {
            let label = ui.label(t("curves.prop")).id;
            egui::ComboBox::from_id_salt("courbes-propriete")
                .selected_text(t(prop_key(&prop)))
                .show_ui(ui, |ui| {
                    for name in &animated {
                        if ui.selectable_label(*name == prop, t(prop_key(name))).clicked() {
                            self.prop = Some((*name).to_owned());
                            self.selected = None;
                            self.channel = 0;
                        }
                    }
                })
                .response
                .labelled_by(label);
            let names = channels(&stored[0].value);
            self.channel = self.channel.min(names.len() - 1);
            if names.len() > 1 {
                ui.separator();
                for (c, name) in names.iter().enumerate() {
                    ui.radio_value(&mut self.channel, c, t(name));
                }
            }
        });
        ui.label(egui::RichText::new(t("curves.hint")).weak().small());

        // Les clés montrées : celles du geste en cours, sinon celles envoyées, sinon celles du projet.
        if self.sent.as_ref().is_some_and(|(rev, _)| *rev != snapshot.revision) {
            self.sent = None;
        }
        let keys: Vec<Keyframe> = match (&self.drag, &self.sent) {
            (Some(drag), _) => drag.keys.clone(),
            (None, Some((_, sent))) => sent.clone(),
            _ => stored.clone(),
        };
        if self.selected.is_some_and(|i| i >= keys.len()) {
            self.selected = None;
        }
        let c = self.channel;
        let view = self.drag.as_ref().map_or_else(|| View::fit(&keys, c, clip.duration.as_secs()), |d| d.view);

        let size = egui::vec2(ui.available_width().max(200.0), (ui.available_height() - 40.0).max(240.0));
        let (rect, background) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
        let weak = ui.visuals().weak_text_color();
        // Repères : une ligne par seconde, quatre niveaux de valeur.
        let font = egui::FontId::proportional(10.0);
        for s in 0..=(view.t1.max(0.0).floor() as i64) {
            let x = view.to_screen(rect, s as f64, view.v0).x;
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1.0, weak.gamma_multiply(0.25)),
            );
            painter.text(
                Pos2::new(x + 3.0, rect.bottom() - 2.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{s} s"),
                font.clone(),
                weak,
            );
        }
        for i in 1..=4 {
            let v = view.v0 + (view.v1 - view.v0) * i as f64 / 4.0;
            let y = view.to_screen(rect, view.t0, v).y;
            painter.line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                Stroke::new(1.0, weak.gamma_multiply(0.15)),
            );
            painter.text(
                Pos2::new(rect.left() + 3.0, y - 1.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{v:.2}"),
                font.clone(),
                weak,
            );
        }
        // La tête de lecture.
        let local = (playhead - clip.start).as_secs();
        if (0.0..=clip.duration.as_secs()).contains(&local) {
            let x = view.to_screen(rect, local, view.v0).x;
            painter
                .line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, theme::ACCENT));
        }
        // Les courbes : les autres composantes en pâle, l'éditée par-dessus.
        let param = Param::Animated(keys.clone());
        let count = channels(&keys[0].value).len();
        for channel in (0..count).filter(|&k| k != c).chain([c]) {
            let points: Vec<Pos2> = (0..=240)
                .map(|i| {
                    let s = clip.duration.as_secs() * i as f64 / 240.0;
                    view.to_screen(rect, s, component(&param.sample(Time::from_secs(s)), channel))
                })
                .collect();
            let color = if channel == c { ui.visuals().strong_text_color() } else { weak.gamma_multiply(0.5) };
            painter.add(egui::Shape::line(points, Stroke::new(if channel == c { 2.0 } else { 1.0 }, color)));
        }

        let mut result: Option<Vec<Keyframe>> = None;
        let point = |k: &Keyframe| view.to_screen(rect, k.time.as_secs(), component(&k.value, c));

        // Les poignées de la clé choisie.
        if let Some(i) = self.selected {
            if let Some(pair) = handles(&keys, i) {
                let (a, b) = (&keys[i], &keys[i + 1]);
                let (ta, tb) = (a.time.as_secs(), b.time.as_secs());
                let (va, vb) = (component(&a.value, c), component(&b.value, c));
                // Une transition plate : les poignées gardent une hauteur lisible.
                let dv = if (vb - va).abs() < 1e-9 { (view.v1 - view.v0) * 0.5 } else { vb - va };
                for (which, (hx, hy)) in pair.into_iter().enumerate() {
                    let at = view.to_screen(rect, ta + hx * (tb - ta), va + hy * dv);
                    let anchor = if which == 0 { point(a) } else { point(b) };
                    painter.line_segment([anchor, at], Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.7)));
                    painter.rect_filled(Rect::from_center_size(at, egui::vec2(8.0, 8.0)), 1.0, theme::ACCENT);
                    let id = ui.scope_id().with(("poignee", i, which));
                    let label = format!("{} {}", t("curves.handle"), which + 1);
                    let response = ui
                        .interact(Rect::from_center_size(at, egui::vec2(14.0, 14.0)), id, Sense::drag())
                        .on_hover_cursor(egui::CursorIcon::Grab);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    if response.drag_started() {
                        self.drag = Some(Drag { keys: keys.clone(), view });
                    }
                    if let (Some(pos), true) = (response.interact_pointer_pos(), response.dragged()) {
                        let (pt, pv) = view.from_screen(rect, pos);
                        let x = if tb > ta { (pt - ta) / (tb - ta) } else { 0.0 };
                        if let Some(drag) = &mut self.drag {
                            drag.keys = set_handle(&keys, i, which, x, (pv - va) / dv);
                        }
                    }
                    if response.drag_stopped() {
                        result = self.drag.take().map(|d| d.keys);
                    }
                }
            }
        }

        // Les clés.
        for (i, key) in keys.iter().enumerate() {
            let at = point(key);
            let chosen = self.selected == Some(i);
            painter.circle_filled(
                at,
                if chosen { 6.0 } else { 5.0 },
                if chosen { theme::ACCENT } else { Color32::WHITE },
            );
            painter.circle_stroke(at, 6.0, Stroke::new(1.0, Color32::BLACK));
            let id = ui.scope_id().with(("cle", i));
            let label = format!("{} {}", t("curves.key"), i + 1);
            let response = ui
                .interact(Rect::from_center_size(at, egui::vec2(14.0, 14.0)), id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            if response.clicked() || response.drag_started() {
                self.selected = Some(i);
            }
            if response.drag_started() {
                self.drag = Some(Drag { keys: keys.clone(), view });
            }
            if let (Some(pos), true) = (response.interact_pointer_pos(), response.dragged()) {
                let (pt, pv) = view.from_screen(rect, pos);
                if let Some(drag) = &mut self.drag {
                    drag.keys = move_key(&keys, i, Time::from_secs(pt), c, pv, fps, clip.duration);
                }
            }
            if response.drag_stopped() {
                result = self.drag.take().map(|d| d.keys);
            }
        }

        // Double-clic sur le fond : une clé de plus.
        if background.double_clicked() {
            if let Some(pos) = background.interact_pointer_pos() {
                let (pt, _) = view.from_screen(rect, pos);
                if let Some(added) = add_key(&keys, Time::from_secs(pt), fps, clip.duration) {
                    self.selected = added.iter().position(|k| k.time == fps.snap(Time::from_secs(pt.max(0.0))));
                    result = Some(added);
                }
            }
        } else if background.clicked() {
            self.selected = None;
        }

        // La clé choisie : son instant, sa transition, la retirer.
        let mut command = None;
        if let Some(i) = self.selected {
            let key = &keys[i];
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} {} · {:.2} s · {:.3}",
                    t("curves.key"),
                    i + 1,
                    key.time.as_secs(),
                    component(&key.value, c)
                ));
                if i + 1 < keys.len() {
                    let label = ui.label(t("curves.interp")).id;
                    let mut chosen = None;
                    egui::ComboBox::from_id_salt("courbes-transition")
                        .selected_text(t(interp_key(key.interp)))
                        .show_ui(ui, |ui| {
                            for (interp, name) in INTERPS {
                                if ui.selectable_label(key.interp == *interp, t(name)).clicked() {
                                    chosen = Some(*interp);
                                }
                            }
                        })
                        .response
                        .labelled_by(label);
                    if let Some(interp) = chosen.filter(|i| *i != key.interp) {
                        let mut changed = keys.clone();
                        changed[i].interp = interp;
                        result = Some(changed);
                    }
                }
                if ui.button(t("curves.delete_key")).clicked() {
                    command = Some(remove_key(clip.id, &prop, &keys, i));
                    self.selected = None;
                }
            });
        }

        if let Some(command) = command {
            return Some(vec![command]);
        }
        let keys = result?;
        if keys == *stored {
            return None;
        }
        self.sent = Some((snapshot.revision, keys.clone()));
        Some(vec![Command::SetClipAnimation { clip_id: clip.id, prop, keys }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(t: f64, v: Value, interp: Interp) -> Keyframe {
        Keyframe { time: Time::from_secs(t), value: v, interp }
    }

    fn n(v: f64) -> Value {
        Value::Number(v)
    }

    #[test]
    fn components_of_points_and_colors() {
        let p = Value::Point(Point { x: 3.0, y: -2.0 });
        assert_eq!((component(&p, 0), component(&p, 1)), (3.0, -2.0));
        assert_eq!(with_component(&p, 1, 5.0), Value::Point(Point { x: 3.0, y: 5.0 }));
        let c = Value::Color(Color { r: 0.1, g: 0.2, b: 0.3, a: 0.4 });
        assert_eq!(component(&c, 3), 0.4);
        assert_eq!(with_component(&c, 3, 2.0), Value::Color(Color { r: 0.1, g: 0.2, b: 0.3, a: 1.0 }), "alpha borné");
        assert_eq!(with_component(&c, 0, -1.0), Value::Color(Color { r: 0.0, g: 0.2, b: 0.3, a: 0.4 }));
        assert_eq!(channels(&p).len(), 2);
        assert_eq!(channels(&n(1.0)).len(), 1);
    }

    #[test]
    fn the_view_frames_the_whole_curve_and_maps_both_ways() {
        // back_out dépasse 1 : la vue le montre.
        let keys = [key(0.0, n(0.0), Interp::BackOut), key(1.0, n(1.0), Interp::Linear)];
        let view = View::fit(&keys, 0, 2.0);
        assert!(view.t0 < 0.0 && view.t1 > 2.0, "une marge de chaque côté : {view:?}");
        assert!(view.v0 < 0.0 && view.v1 > 1.1, "{view:?}");
        let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), egui::vec2(200.0, 100.0));
        let p = view.to_screen(rect, 0.5, 0.25);
        let (t, v) = view.from_screen(rect, p);
        assert!((t - 0.5).abs() < 1e-5 && (v - 0.25).abs() < 1e-5);
        // Une courbe plate a quand même une hauteur.
        let flat = View::fit(&[key(0.0, n(5.0), Interp::Linear)], 0, 1.0);
        assert!(flat.v1 - flat.v0 > 1.0);
    }

    #[test]
    fn a_key_moves_on_frames_between_its_neighbours() {
        let fps = Fps::new(30, 1);
        let keys =
            [key(0.0, n(0.0), Interp::Linear), key(1.0, n(1.0), Interp::Linear), key(2.0, n(0.0), Interp::Linear)];
        let duration = Time::from_secs(3.0);
        let moved = move_key(&keys, 1, Time::from_secs(1.51), 0, 0.5, fps, duration);
        assert_eq!(moved[1].time, fps.snap(Time::from_secs(1.51)));
        assert_eq!(moved[1].value, n(0.5));
        // Pas au-delà de la voisine : une image avant elle.
        let blocked = move_key(&keys, 1, Time::from_secs(5.0), 0, 1.0, fps, duration);
        assert_eq!(blocked[1].time, Time::from_secs(2.0) - fps.frame());
        let first = move_key(&keys, 0, Time::from_secs(-1.0), 0, 0.0, fps, duration);
        assert_eq!(first[0].time, Time::ZERO);
        let last = move_key(&keys, 2, Time::from_secs(9.0), 0, 0.0, fps, duration);
        assert_eq!(last[2].time, Time::from_secs(3.0));
    }

    #[test]
    fn handles_turn_the_transition_into_a_bezier() {
        let keys = [key(0.0, n(0.0), Interp::EaseOut), key(1.0, n(1.0), Interp::Linear)];
        assert_eq!(handles(&keys, 0), Some([(0.0, 0.0), (0.58, 1.0)]));
        assert_eq!(handles(&keys, 1), None, "la dernière clé n'a pas de transition");
        let changed = set_handle(&keys, 0, 1, 1.4, 0.8);
        assert_eq!(changed[0].interp, Interp::Bezier([0.0, 0.0, 1.0, 0.8]), "x borné à 1");
        let hold = [key(0.0, n(0.0), Interp::Hold), key(1.0, n(1.0), Interp::Linear)];
        assert_eq!(handles(&hold, 0), None);
        assert_eq!(set_handle(&hold, 0, 0, 0.2, 0.0)[0].interp, Interp::Bezier([0.2, 0.0, 2.0 / 3.0, 2.0 / 3.0]));
    }

    #[test]
    fn keys_are_added_on_the_curve_and_removed() {
        let fps = Fps::new(30, 1);
        let keys = [key(0.0, n(0.0), Interp::Smooth), key(2.0, n(1.0), Interp::Linear)];
        let duration = Time::from_secs(4.0);
        let added = add_key(&keys, Time::from_secs(1.0), fps, duration).unwrap();
        assert_eq!(added.len(), 3);
        assert_eq!(added[1].value, n(0.5), "sur la courbe : la valeur ne saute pas");
        assert_eq!(added[1].interp, Interp::Smooth);
        assert!(add_key(&added, Time::from_secs(1.0), fps, duration).is_none(), "déjà une clé là");
        assert!(
            matches!(remove_key(7, "opacity", &added, 1), Command::SetClipAnimation { ref keys, .. } if keys.len() == 2)
        );
        assert!(matches!(
            remove_key(7, "opacity", &keys[..1], 0),
            Command::SetClipProp { value: Value::Number(v), .. } if v == 0.0
        ));
    }
}
