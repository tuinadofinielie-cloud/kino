//! La géométrie de la timeline, sans dessin : passage du temps aux pixels,
//! zoom autour d'un point, graduations de la règle, place des pistes.
//!
//! Les temps restent en ticks entiers ; seuls les pixels sont flottants.

use kino_core::{Fps, Sequence, Time, TrackKind, TICKS_PER_SECOND};

/// Zoom extrêmes : une heure sur 180 pixels, une image sur 200 pixels à 60 i/s.
pub const MIN_PX_PER_SEC: f32 = 0.05;
pub const MAX_PX_PER_SEC: f32 = 12_000.0;
/// Zoom d'une séquence vide.
pub const DEFAULT_PX_PER_SEC: f32 = 40.0;

/// Hauteur des pistes.
pub const VIDEO_HEIGHT: f32 = 54.0;
pub const AUDIO_HEIGHT: f32 = 44.0;
/// Espace entre deux pistes.
pub const TRACK_GAP: f32 = 2.0;

/// La fenêtre de temps visible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeView {
    /// Instant au bord gauche (jamais négatif).
    pub left: Time,
    pub px_per_sec: f32,
}

impl Default for TimeView {
    fn default() -> TimeView {
        TimeView { left: Time::ZERO, px_per_sec: DEFAULT_PX_PER_SEC }
    }
}

fn secs(px: f64, px_per_sec: f32) -> Time {
    Time((px / px_per_sec as f64 * TICKS_PER_SECOND as f64).round() as i64)
}

impl TimeView {
    /// Abscisse de `t`, depuis le bord gauche de la zone des pistes.
    pub fn x(&self, t: Time) -> f32 {
        ((t.0 - self.left.0) as f64 / TICKS_PER_SECOND as f64 * self.px_per_sec as f64) as f32
    }

    /// L'instant sous l'abscisse `x`.
    pub fn time(&self, x: f32) -> Time {
        self.left + secs(x as f64, self.px_per_sec)
    }

    /// Durée couverte par `px` pixels.
    pub fn span(&self, px: f32) -> Time {
        secs(px as f64, self.px_per_sec)
    }

    /// Multiplie le zoom par `factor` en gardant l'instant sous `anchor_x` à sa place.
    pub fn zoom(&mut self, factor: f32, anchor_x: f32) {
        let anchor = self.time(anchor_x);
        self.px_per_sec = (self.px_per_sec * factor).clamp(MIN_PX_PER_SEC, MAX_PX_PER_SEC);
        self.left = (anchor - secs(anchor_x as f64, self.px_per_sec)).max(Time::ZERO);
    }

    /// Décale la vue de `dx` pixels (positif : vers la droite, plus tard).
    pub fn scroll(&mut self, dx: f32) {
        self.left = (self.left + secs(dx as f64, self.px_per_sec)).max(Time::ZERO);
    }

    /// Toute la séquence dans `width` pixels (avec une petite marge à droite).
    pub fn fit(&mut self, duration: Time, width: f32) {
        self.left = Time::ZERO;
        self.px_per_sec = if duration > Time::ZERO && width > 0.0 {
            (width as f64 * 0.95 / duration.as_secs()) as f32
        } else {
            DEFAULT_PX_PER_SEC
        }
        .clamp(MIN_PX_PER_SEC, MAX_PX_PER_SEC);
    }

    /// Fait défiler la vue pour que `t` soit visible dans `width` pixels ; vrai si elle a bougé.
    pub fn reveal(&mut self, t: Time, width: f32) -> bool {
        let x = self.x(t);
        if (0.0..=width).contains(&x) {
            return false;
        }
        // `t` au quart de la largeur : on voit ce qui précède et ce qui suit.
        self.left = (t - secs(width as f64 * 0.25, self.px_per_sec)).max(Time::ZERO);
        true
    }
}

/// Pas des graduations, du plus fin au plus large : en images, puis en secondes.
fn candidates(fps: Fps) -> Vec<Time> {
    let mut steps: Vec<Time> = [1, 2, 5, 10].iter().map(|&n| fps.frames_to_time(n)).collect();
    let seconds = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200];
    steps.extend(seconds.iter().map(|&s| Time(s * TICKS_PER_SECOND)));
    steps
}

/// Graduations de la règle : le pas des grandes (avec un timecode), au moins
/// `min_px` pixels entre elles, et celui des petites (`None` s'il n'y en a pas).
pub fn ruler_steps(fps: Fps, px_per_sec: f32, min_px: f32) -> (Time, Option<Time>) {
    let all = candidates(fps);
    let px = |t: Time| (t.as_secs() * px_per_sec as f64) as f32;
    let major = all.iter().copied().find(|&t| px(t) >= min_px).unwrap_or(*all.last().unwrap());
    // Les petites : le plus grand pas plus fin qui divise la grande et reste lisible.
    let minor = all.iter().copied().filter(|&t| t < major && major.0 % t.0 == 0 && px(t) >= 6.0).max_by_key(|t| t.0);
    (major, minor)
}

/// Les multiples de `step` entre `from` et `to` (bornes comprises).
pub fn ticks(step: Time, from: Time, to: Time) -> impl Iterator<Item = Time> {
    let step_ticks = step.0.max(1);
    let first = (from.0.max(0) + step_ticks - 1) / step_ticks;
    (first..).map(move |n| Time(n * step.0)).take_while(move |t| *t <= to)
}

/// Une piste à l'écran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// Indice dans `sequence.tracks`.
    pub track: usize,
    /// Haut de la piste, depuis le haut de la zone des pistes (avant défilement).
    pub top: f32,
    pub height: f32,
}

/// Les pistes de haut en bas : vidéo d'abord, la dernière (dessinée
/// par-dessus les autres) tout en haut ; puis l'audio, dans l'ordre.
pub fn rows(sequence: &Sequence) -> Vec<Row> {
    let tracks = &sequence.tracks;
    let video = (0..tracks.len()).rev().filter(|&i| tracks[i].kind == TrackKind::Video);
    let audio = (0..tracks.len()).filter(|&i| tracks[i].kind == TrackKind::Audio);
    let mut top = 0.0;
    video
        .chain(audio)
        .map(|track| {
            let height = match tracks[track].kind {
                TrackKind::Video => VIDEO_HEIGHT,
                TrackKind::Audio => AUDIO_HEIGHT,
            };
            let row = Row { track, top, height };
            top += height + TRACK_GAP;
            row
        })
        .collect()
}

/// Hauteur totale des pistes.
pub fn rows_height(rows: &[Row]) -> f32 {
    rows.last().map_or(0.0, |r| r.top + r.height)
}
