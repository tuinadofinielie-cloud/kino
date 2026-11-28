//! Repérer les changements de plan : la répartition des couleurs (histogramme de luminance et des deux
//! chrominances, sur une image réduite) change d'un coup entre deux images.
//!
//! Le seuil est adaptatif : une coupe doit dépasser `threshold` **et** être nettement plus forte que les
//! différences des images précédentes. Un plan qui bouge beaucoup (caméra à l'épaule, flash) ne coupe donc pas
//! à tort, et deux coupes sont séparées d'au moins `min_shot`.
//!
//! Le résultat devient des commandes ordinaires : `SplitClip` aux coupes, ou `AddMarker`.

use kino_core::{Clip, Command, Id, MarkerColor, MediaKind, Project, Source, Time, TrackKind};
use kino_media::VideoStream;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Taille des images analysées : assez pour les couleurs, très rapide à décoder.
const SIZE: (u32, u32) = (64, 36);
const BINS: usize = 16;
/// Nombre de différences récentes qui servent de référence.
const RECENT: usize = 12;

pub type Histogram = [f32; 3 * BINS];

/// Histogramme normalisé (somme 1 par canal) de Y, Cb, Cr d'une image RGBA.
pub fn histogram(rgba: &[u8]) -> Histogram {
    let mut h = [0f32; 3 * BINS];
    let mut n = 0f32;
    for px in rgba.as_chunks::<4>().0 {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let cb = 128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b;
        let cr = 128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b;
        for (c, v) in [y, cb, cr].into_iter().enumerate() {
            let bin = ((v.clamp(0.0, 255.0) / 256.0) * BINS as f32) as usize;
            h[c * BINS + bin.min(BINS - 1)] += 1.0;
        }
        n += 1.0;
    }
    if n > 0.0 {
        h.iter_mut().for_each(|v| *v /= n);
    }
    h
}

/// Différence de deux histogrammes, de 0 (mêmes couleurs) à 1 (rien en commun) : moyenne des trois canaux.
pub fn distance(a: &Histogram, b: &Histogram) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / 6.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneOptions {
    /// Différence minimale pour une coupe (0 à 1). 0,3 par défaut.
    pub threshold: f32,
    /// Plan le plus court accepté. 0,5 s par défaut.
    pub min_shot: Time,
}

impl Default for SceneOptions {
    fn default() -> SceneOptions {
        SceneOptions { threshold: 0.3, min_shot: Time::from_secs(0.5) }
    }
}

/// Reçoit les images une à une, dit où sont les coupes.
pub struct CutDetector {
    options: SceneOptions,
    previous: Option<Histogram>,
    recent: VecDeque<f32>,
    last_cut: Option<Time>,
}

impl CutDetector {
    pub fn new(options: SceneOptions) -> CutDetector {
        CutDetector { options, previous: None, recent: VecDeque::new(), last_cut: None }
    }

    /// L'image montrée à l'instant `t` ; `Some(force)` si un nouveau plan commence ici.
    pub fn push(&mut self, t: Time, h: Histogram) -> Option<f32> {
        let Some(prev) = self.previous.replace(h) else {
            self.last_cut = Some(t);
            return None;
        };
        let d = distance(&prev, &self.previous.expect("posé juste avant"));
        let mean =
            if self.recent.is_empty() { 0.0 } else { self.recent.iter().sum::<f32>() / self.recent.len() as f32 };
        let far_enough = self.last_cut.is_none_or(|c| t - c >= self.options.min_shot);
        let cut = d >= self.options.threshold && d >= 3.0 * mean + 0.05 && far_enough;
        if cut {
            self.last_cut = Some(t);
            // Le nouveau plan repart d'une référence neuve.
            self.recent.clear();
        } else {
            self.recent.push_back(d);
            if self.recent.len() > RECENT {
                self.recent.pop_front();
            }
        }
        cut.then_some(d)
    }
}

/// Une coupe trouvée dans un clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub clip_id: Id,
    /// Instant de la séquence où commence le nouveau plan (aligné sur les images).
    pub time: Time,
    /// Force de la coupe (différence des couleurs, 0 à 1).
    pub score: f32,
}

/// Les clips vidéo (lus dans un fichier vidéo) de la séquence.
fn video_clips(project: &Project, sequence_id: Id) -> Result<Vec<&Clip>, String> {
    let seq = project.sequence(sequence_id).ok_or(format!("séquence {sequence_id} introuvable"))?;
    Ok(seq
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter(
            |c| matches!(c.source, Source::Media(m) if project.media(m).is_some_and(|m| m.kind == MediaKind::Video)),
        )
        .collect())
}

/// Les coupes de toutes les vidéos de la séquence, dans l'ordre du temps. Les bords des clips ne comptent pas
/// (c'est déjà un changement de plan). `progress` reçoit l'avancement (0 à 1) ; `cancel` arrête au plus tôt
/// (les coupes déjà trouvées sont rendues).
pub fn sequence_cuts(
    project: &Project,
    sequence_id: Id,
    options: SceneOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Cut>, String> {
    let seq = project.sequence(sequence_id).ok_or(format!("séquence {sequence_id} introuvable"))?;
    let fps = seq.settings.fps;
    let frame = fps.frames_to_time(1);
    let clips = video_clips(project, sequence_id)?;
    let total: i64 = clips.iter().map(|c| c.duration.0).sum::<i64>().max(1);
    let mut done = 0i64;
    let mut cuts = Vec::new();
    for clip in clips {
        let Source::Media(media_id) = clip.source else { continue };
        let media = project.media(media_id).ok_or(format!("média {media_id} introuvable"))?;
        let path = Path::new(&media.path);
        let info = kino_media::probe(path).map_err(|e| format!("{} : {e}", media.path))?;
        let mut stream: Option<VideoStream> = None;
        let mut detector = CutDetector::new(options);
        let mut t = clip.start;
        while t < clip.end() {
            if cancel.load(Ordering::Relaxed) {
                return Ok(cuts);
            }
            let source = clip.source_time(t - clip.start);
            if stream.is_none() || clip.speed.is_reversed() {
                stream = Some(VideoStream::open(path, &info, source, Some(SIZE)).map_err(|e| e.to_string())?);
            }
            let (_, image) = stream.as_mut().expect("ouvert").frame_at(source).map_err(|e| e.to_string())?;
            if let Some(score) = detector.push(t, histogram(&image.pixels)) {
                cuts.push(Cut { clip_id: clip.id, time: t, score });
            }
            t = t + frame;
            progress((done + (t - clip.start).0) as f32 / total as f32);
        }
        done += clip.duration.0;
    }
    cuts.sort_by_key(|c| c.time);
    Ok(cuts)
}

/// Les commandes qui posent les coupes : `SplitClip` (de la dernière à la première, pour que chaque coupe vise
/// encore le même clip), ou un repère par coupe.
pub fn cut_commands(sequence_id: Id, cuts: &[Cut], as_markers: bool) -> Vec<Command> {
    let mut ordered = cuts.to_vec();
    ordered.sort_by_key(|c| std::cmp::Reverse(c.time));
    if as_markers {
        ordered.reverse();
        return ordered
            .iter()
            .map(|c| Command::AddMarker {
                sequence_id: Some(sequence_id),
                clip_id: None,
                time: c.time,
                duration: Time::ZERO,
                name: "Plan".into(),
                note: String::new(),
                color: MarkerColor::default(),
            })
            .collect();
    }
    ordered.iter().map(|c| Command::SplitClip { clip_id: c.clip_id, at: c.time }).collect()
}
