//! Recadrage automatique vers un format plus étroit (9:16, 4:5, 1:1) : une nouvelle séquence montre la séquence
//! d'origine (précomposition) à la même hauteur, et sa position suit le sujet de gauche à droite.
//!
//! Le sujet, faute de modèle : là où l'image bouge et contraste le plus (saillance), mesuré sur la vidéo du dessus
//! toutes les 0,2 s, avec une légère préférence pour le centre. La trajectoire est lissée à l'intérieur de chaque
//! plan (moyenne glissante d'une seconde) et repart de zéro à chaque coupe (clip suivant, ou changement de plan
//! repéré comme en 7.3) : le cadre saute avec la coupe au lieu de glisser à travers.
//!
//! Le résultat est fait de commandes ordinaires : `AddSequence`, `AddTrack`, `AddClip` (la séquence d'origine en
//! source, son compris), `SetClipAnimation` sur `position`. On le retouche à la main comme n'importe quelle
//! animation.

use crate::geometry::layer_to_sequence;
use crate::scene::{histogram, CutDetector, SceneOptions};
use kino_core::{
    Clip, Command, Editor, Id, Interp, Keyframe, MediaKind, Point, Project, Source, Time, TrackKind, Value,
};
use kino_media::VideoStream;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Images analysées : petites, la saillance n'a pas besoin de détails.
const SIZE: (u32, u32) = (64, 36);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReframeOptions {
    /// Largeur et hauteur du format voulu (9:16 par défaut).
    pub aspect: (u32, u32),
    /// Intervalle entre deux mesures du sujet (0,2 s).
    pub step: Time,
    /// Fenêtre de lissage (1 s).
    pub smoothing: Time,
}

impl Default for ReframeOptions {
    fn default() -> ReframeOptions {
        ReframeOptions { aspect: (9, 16), step: Time::from_secs(0.2), smoothing: Time::from_secs(1.0) }
    }
}

/// Le centre du sujet, en pixels de la séquence d'origine, à un instant ; `plan` change à chaque coupe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub time: Time,
    pub x: f64,
    pub shot: usize,
}

/// Le centre (x, en pixels de l'image analysée) de ce qui bouge et contraste, `None` sur une image unie.
pub fn saliency_x(gray: &[f32], previous: Option<&[f32]>, w: usize, h: usize) -> Option<f64> {
    let (mut sum, mut weighted) = (0.0f64, 0.0f64);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            let gx = gray[i + 1] - gray[i - 1];
            let gy = gray[i + w] - gray[i - w];
            let contrast = (gx * gx + gy * gy).sqrt();
            let motion = previous.map_or(0.0, |p| (gray[i] - p[i]).abs());
            // Le mouvement compte plus que le contraste : un décor détaillé n'est pas un sujet.
            let score = (contrast + 3.0 * motion) as f64;
            // Légère préférence pour le centre, à score égal.
            let dx = (x as f64 + 0.5) / w as f64 - 0.5;
            let weight = score * score * (1.0 - 0.6 * dx * dx);
            sum += weight;
            weighted += weight * (x as f64 + 0.5);
        }
    }
    (sum > 1e-6).then(|| weighted / sum)
}

fn gray(rgba: &[u8]) -> Vec<f32> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0)
        .collect()
}

/// La vidéo visible tout en haut à l'instant `t` de la séquence (les titres et les couleurs sont ignorés).
fn top_video(project: &Project, sequence_id: Id, t: Time) -> Option<&Clip> {
    let seq = project.sequence(sequence_id)?;
    seq.tracks
        .iter()
        .rev()
        .filter(|tr| tr.kind == TrackKind::Video && !tr.muted)
        .filter_map(|tr| tr.clips.iter().find(|c| c.start <= t && t < c.end()))
        .find(|c| matches!(c.source, Source::Media(m) if project.media(m).is_some_and(|m| m.kind == MediaKind::Video)))
}

/// La trajectoire du sujet dans la séquence, toutes les `options.step`, lissée par plan.
pub fn subject_track(
    project: &Project,
    sequence_id: Id,
    options: ReframeOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Sample>, String> {
    let seq = project.sequence(sequence_id).ok_or(format!("séquence {sequence_id} introuvable"))?;
    let (sw, sh) = (seq.settings.width as f64, seq.settings.height as f64);
    let duration = seq.duration();
    let step = seq.settings.fps.snap(options.step).max(seq.settings.fps.frames_to_time(1));
    let mut streams: HashMap<Id, VideoStream> = HashMap::new();
    let mut infos: HashMap<Id, kino_media::MediaInfo> = HashMap::new();
    let mut raw: Vec<(Time, Option<f64>, usize)> = Vec::new();
    let mut previous: Option<(Id, Vec<f32>)> = None;
    let mut detector = CutDetector::new(SceneOptions { min_shot: step, ..SceneOptions::default() });
    let mut shot = 0usize;
    let mut t = Time::ZERO;
    while t < duration {
        if cancel.load(Ordering::Relaxed) {
            return Err("recadrage arrêté".into());
        }
        progress(t.0 as f32 / duration.0.max(1) as f32);
        let Some(clip) = top_video(project, sequence_id, t) else {
            if previous.take().is_some() {
                shot += 1;
            }
            raw.push((t, None, shot));
            t = t + step;
            continue;
        };
        let Source::Media(media_id) = clip.source else { unreachable!("vidéo d'un média") };
        let media = project.media(media_id).ok_or(format!("média {media_id} introuvable"))?;
        let info = match infos.entry(media_id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(kino_media::probe(Path::new(&media.path)).map_err(|e| format!("{} : {e}", media.path))?)
            }
        };
        let info = &*info;
        let source = clip.source_time(t - clip.start);
        if !streams.contains_key(&clip.id) || clip.speed.is_reversed() {
            let s = VideoStream::open(Path::new(&media.path), info, source, Some(SIZE)).map_err(|e| e.to_string())?;
            streams.insert(clip.id, s);
        }
        let (_, frame) = streams.get_mut(&clip.id).expect("ouvert").frame_at(source).map_err(|e| e.to_string())?;
        let g = gray(&frame.pixels);
        let same_clip = previous.as_ref().is_some_and(|(id, _)| *id == clip.id);
        let cut = detector.push(t, histogram(&frame.pixels)).is_some();
        if (!same_clip && previous.is_some()) || (same_clip && cut) {
            shot += 1;
        }
        let prev = previous.as_ref().filter(|(id, _)| *id == clip.id && !cut).map(|(_, g)| g.as_slice());
        let x = saliency_x(&g, prev, SIZE.0 as usize, SIZE.1 as usize).map(|x| {
            // Image analysée → calque du clip (depuis son centre) → séquence.
            let mw = info.width.unwrap_or(SIZE.0) as f64;
            let layer = Point { x: x / SIZE.0 as f64 * mw - mw / 2.0, y: 0.0 };
            layer_to_sequence(clip, t - clip.start, layer, (sw, sh)).x
        });
        raw.push((t, x, shot));
        previous = Some((clip.id, g));
        t = t + step;
    }
    progress(1.0);
    // Lissage par plan : moyenne des mesures à moins d'une demi-fenêtre ; sans mesure, le centre.
    let half = Time(options.smoothing.0 / 2);
    Ok(raw
        .iter()
        .map(|&(time, _, shot)| {
            let near: Vec<f64> = raw
                .iter()
                .filter(|(u, x, s)| *s == shot && x.is_some() && (*u - time).0.abs() <= half.0)
                .filter_map(|(_, x, _)| *x)
                .collect();
            let x = if near.is_empty() { sw / 2.0 } else { near.iter().sum::<f64>() / near.len() as f64 };
            Sample { time, x, shot }
        })
        .collect())
}

/// Largeur de la séquence recadrée : même hauteur, au format voulu, arrondie à un nombre pair.
pub fn reframed_width(height: u32, aspect: (u32, u32)) -> u32 {
    let w = (height as u64 * aspect.0 as u64 / aspect.1.max(1) as u64) as u32;
    (w / 2 * 2).max(2)
}

/// Les commandes qui créent la séquence recadrée et animent sa position. Renvoie aussi l'identifiant qu'aura la
/// nouvelle séquence (les commandes sont jouées sur une copie pour le connaître).
pub fn reframe_commands(
    project: &Project,
    sequence_id: Id,
    samples: &[Sample],
    options: ReframeOptions,
) -> Result<(Vec<Command>, Id), String> {
    let seq = project.sequence(sequence_id).ok_or(format!("séquence {sequence_id} introuvable"))?;
    let (sw, sh) = (seq.settings.width, seq.settings.height);
    let width = reframed_width(sh, options.aspect);
    if width >= sw {
        return Err(format!(
            "le format {}:{} n'est pas plus étroit que la séquence ({sw}×{sh}) : rien à recadrer",
            options.aspect.0, options.aspect.1
        ));
    }
    let duration = seq.duration();
    if duration <= Time::ZERO {
        return Err("la séquence est vide".into());
    }
    let has_audio = seq.tracks.iter().any(|t| t.kind == TrackKind::Audio && !t.clips.is_empty());
    let mut scratch = Editor::new(project.clone());
    let mut commands = Vec::new();
    let mut run = |cmd: Command, commands: &mut Vec<Command>| -> Result<Vec<Id>, String> {
        let ids = scratch.apply(cmd.clone()).map_err(|e| e.0)?;
        commands.push(cmd);
        Ok(ids)
    };
    let name = format!("{} {}:{}", seq.name, options.aspect.0, options.aspect.1);
    let new_seq = run(
        Command::AddSequence {
            name: Some(name),
            width: Some(width),
            height: Some(sh),
            fps: Some(seq.settings.fps),
            sample_rate: Some(seq.settings.sample_rate),
        },
        &mut commands,
    )?[0];
    let video =
        run(Command::AddTrack { sequence_id: Some(new_seq), kind: TrackKind::Video, name: None }, &mut commands)?[0];
    let audio = if has_audio {
        Some(
            run(Command::AddTrack { sequence_id: Some(new_seq), kind: TrackKind::Audio, name: None }, &mut commands)?
                [0],
        )
    } else {
        None
    };
    let clip = run(
        Command::AddClip {
            track_id: video,
            media_id: None,
            source_sequence_id: Some(sequence_id),
            generator: None,
            start: Time::ZERO,
            source_in: None,
            duration: Some(duration),
            audio_track_id: audio,
        },
        &mut commands,
    )?[0];
    // Décalage du calque : le sujet au centre, sans laisser voir le bord de l'image.
    let limit = (sw - width) as f64 / 2.0;
    let offset = |x: f64| (sw as f64 / 2.0 - x).clamp(-limit, limit).round();
    let mut keys: Vec<Keyframe> = Vec::new();
    for (i, s) in samples.iter().enumerate() {
        let next_cut = samples.get(i + 1).is_some_and(|n| n.shot != s.shot);
        let value = Value::Point(Point { x: offset(s.x), y: 0.0 });
        if keys.last().is_some_and(|k| k.value == value) && !next_cut {
            continue;
        }
        let interp = if next_cut { Interp::Hold } else { Interp::Smooth };
        keys.push(Keyframe { time: s.time, value, interp });
    }
    if keys.is_empty() {
        keys.push(Keyframe { time: Time::ZERO, value: Value::Point(Point { x: 0.0, y: 0.0 }), interp: Interp::Linear });
    }
    run(Command::SetClipAnimation { clip_id: clip, prop: "position".into(), keys }, &mut commands)?;
    Ok((commands, new_seq))
}
