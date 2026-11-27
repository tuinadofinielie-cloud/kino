//! Le suivi d'un point d'un clip vidéo de la timeline, image par image de la
//! séquence, sur les images du média (avant transformation du clip) ; puis son
//! application, en commandes ordinaires :
//! - à un autre clip, qui suit le point (sa position garde l'écart du départ) ;
//! - au clip suivi lui-même, à l'inverse : stabilisation (le point reste immobile
//!   dans la séquence) ;
//! - à un masque (son centre, ou tout son tracé), qui suit le point.

use crate::geometry::{layer_to_sequence, sequence_to_layer};
use crate::track::{Gray, Step, Tracker, TrackerOptions};
use kino_core::{Clip, Command, Id, Interp, Keyframe, MaskShape, MediaKind, Point, Project, Source, Time, Value};
use kino_media::VideoStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Ce qu'on suit.
#[derive(Clone, Debug)]
pub struct TrackRequest {
    pub clip_id: Id,
    /// Instant de la séquence où le point est désigné (calé sur une image).
    pub at: Time,
    /// Le point, en pixels de la séquence, tel que `render_frame` le montre à `at`.
    pub point: Point,
    /// Jusqu'où suivre (exclu ; au plus la fin du clip). Avant `at` : à rebours.
    pub until: Time,
    pub options: TrackerOptions,
}

/// Le point à une image de la séquence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackSample {
    /// Instant de la séquence.
    pub time: Time,
    /// Dans le calque du clip suivi (pixels depuis son centre).
    pub layer: Point,
    /// Dans la séquence, avec la transformation du clip à cet instant.
    pub sequence: Point,
    pub score: f64,
}

/// Le résultat : une image par échantillon, de `at` vers `until`.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub clip_id: Id,
    pub samples: Vec<TrackSample>,
    /// Instant où le point a été perdu, s'il l'a été (le suivi s'arrête là).
    pub lost_at: Option<Time>,
    /// Arrêté avant la fin à la demande.
    pub cancelled: bool,
}

/// Où mettre le suivi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Ce clip suit le point.
    Clip(Id),
    /// Le clip suivi est stabilisé.
    Stabilize,
    /// Ce masque suit le point.
    Mask { clip_id: Id, mask_id: Id },
}

/// Le clip, et la taille et la cadence de sa séquence.
fn locate(project: &Project, clip_id: Id) -> Result<(&Clip, (f64, f64), kino_core::Fps), String> {
    for seq in &project.sequences {
        for track in &seq.tracks {
            if let Some(clip) = track.clips.iter().find(|c| c.id == clip_id) {
                let s = &seq.settings;
                return Ok((clip, (s.width as f64, s.height as f64), s.fps));
            }
        }
    }
    Err(format!("clip {clip_id} introuvable"))
}

/// Suit le point. `progress` reçoit l'avancement (de 0 à 1) ; `cancel` arrête
/// au prochain pas (le début du suivi est rendu).
pub fn track_clip(
    project: &Project,
    req: &TrackRequest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Track, String> {
    let (clip, seq, fps) = locate(project, req.clip_id)?;
    let Source::Media(media_id) = clip.source else {
        return Err(format!("le clip {} n'est pas une vidéo : rien à suivre", clip.id));
    };
    let media = project.media(media_id).ok_or_else(|| format!("média {media_id} introuvable"))?;
    if media.kind != MediaKind::Video {
        return Err(format!("le clip {} n'est pas une vidéo : rien à suivre (image fixe ou son)", clip.id));
    }
    let path = Path::new(&media.path);
    let info = kino_media::probe(path).map_err(|e| e.to_string())?;
    let (Some(w), Some(h)) = (info.width, info.height) else {
        return Err(format!("{} : dimensions inconnues", media.path));
    };
    let half = (w as f64 / 2.0, h as f64 / 2.0);

    // Les images de la séquence où le clip est visible, de `at` vers `until`.
    let frame = fps.frames_to_time(1);
    let last = clip.end() - frame;
    let start = fps.snap(req.at);
    if start < clip.start || start > last {
        return Err(format!(
            "{:.3} s est hors du clip {} ({:.3} s à {:.3} s)",
            req.at.as_secs(),
            clip.id,
            clip.start.as_secs(),
            clip.end().as_secs()
        ));
    }
    let backward = req.until < start;
    let stop = if backward { fps.snap(req.until).max(clip.start) } else { fps.snap(req.until).min(clip.end()) };
    let mut times = Vec::new();
    let mut t = start;
    while if backward { t >= stop } else { t < stop || t == start } {
        times.push(t);
        t = if backward { t - frame } else { t + frame };
    }

    let local = |t: Time| t - clip.start;
    let layer = sequence_to_layer(clip, local(start), req.point, seq)
        .ok_or_else(|| format!("le clip {} est écrasé à rien (échelle 0) : rien à viser", clip.id))?;
    let media_px = |p: Point| (p.x + half.0, p.y + half.1);
    let (x0, y0) = media_px(layer);
    if x0 < 0.0 || y0 < 0.0 || x0 >= w as f64 || y0 >= h as f64 {
        return Err(format!(
            "le point ({:.0}, {:.0}) de la séquence tombe hors de l'image du clip {} à cet instant",
            req.point.x, req.point.y, clip.id
        ));
    }

    let mut stream: Option<VideoStream> = None;
    let mut gray_at = |t: Time| -> Result<Gray, String> {
        let source = clip.source_time(local(t));
        if stream.is_none() || backward {
            // À rebours, chaque image demande de relancer le décodage : on rouvre au plus près.
            stream = Some(VideoStream::open(path, &info, source, None).map_err(|e| e.to_string())?);
        }
        let (_, frame) = stream.as_mut().expect("ouvert").frame_at(source).map_err(|e| e.to_string())?;
        Ok(Gray::from_frame(&frame))
    };

    let mut tracker = Tracker::new(&gray_at(start)?, x0, y0, req.options)?;
    let sample = |t: Time, (x, y): (f64, f64), score: f64| {
        let l = Point { x: x - half.0, y: y - half.1 };
        TrackSample { time: t, layer: l, sequence: layer_to_sequence(clip, local(t), l, seq), score }
    };
    let mut out =
        Track { clip_id: clip.id, samples: vec![sample(start, (x0, y0), 1.0)], lost_at: None, cancelled: false };
    for (i, &t) in times.iter().enumerate().skip(1) {
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        match tracker.step(&gray_at(t)?) {
            Step::Found { x, y, score } => out.samples.push(sample(t, (x, y), score)),
            Step::Lost { .. } => {
                out.lost_at = Some(t);
                break;
            }
        }
        progress(i as f32 / (times.len() - 1).max(1) as f32);
    }
    if out.samples.len() == times.len() {
        progress(1.0);
    }
    Ok(out)
}

fn key(time: Time, value: Value) -> Keyframe {
    Keyframe { time, value, interp: Interp::Linear }
}

fn sub(a: Point, b: Point) -> Point {
    Point { x: a.x - b.x, y: a.y - b.y }
}

fn add(a: Point, b: Point) -> Point {
    Point { x: a.x + b.x, y: a.y + b.y }
}

fn position(clip: &Clip, local: Time) -> Point {
    match clip.prop("position", local) {
        Some(Value::Point(p)) => p,
        _ => Point { x: 0.0, y: 0.0 },
    }
}

/// Les commandes qui posent le suivi sur `target` (une clé par image ; une
/// seule commande par propriété, donc un seul Ctrl+Z dans un lot).
pub fn apply(project: &Project, track: &Track, target: Target) -> Result<Vec<Command>, String> {
    let Some(first) = track.samples.first() else {
        return Err("suivi vide".into());
    };
    let (tracked, seq, _) = locate(project, track.clip_id)?;
    let mut samples = track.samples.clone();
    samples.sort_by_key(|s| s.time);
    match target {
        Target::Stabilize => {
            // Le point reste là où il était à la première image : la position compense son mouvement.
            let keys = samples
                .iter()
                .map(|s| {
                    let local = s.time - tracked.start;
                    key(local, Value::Point(add(position(tracked, local), sub(first.sequence, s.sequence))))
                })
                .collect();
            Ok(vec![Command::SetClipAnimation { clip_id: tracked.id, prop: "position".into(), keys }])
        }
        Target::Clip(id) => {
            if id == tracked.id {
                return Err("un clip ne se suit pas lui-même : `stabilize` pour le stabiliser".into());
            }
            let (other, _, _) = locate(project, id)?;
            let inside: Vec<_> = samples.iter().filter(|s| s.time >= other.start && s.time < other.end()).collect();
            let Some(base) = inside.first() else {
                return Err(format!("le clip {id} n'est pas à l'écran pendant le suivi"));
            };
            let start = position(other, base.time - other.start);
            let keys = inside
                .iter()
                .map(|s| key(s.time - other.start, Value::Point(add(start, sub(s.sequence, base.sequence)))))
                .collect();
            Ok(vec![Command::SetClipAnimation { clip_id: id, prop: "position".into(), keys }])
        }
        Target::Mask { clip_id, mask_id } => {
            let (owner, _, _) = locate(project, clip_id)?;
            let mask = owner
                .masks
                .iter()
                .find(|m| m.id == mask_id)
                .ok_or_else(|| format!("masque {mask_id} introuvable sur le clip {clip_id}"))?;
            // Le point dans le calque du clip qui porte le masque.
            let in_owner = |s: &TrackSample| -> Option<Point> {
                if owner.id == tracked.id {
                    Some(s.layer)
                } else {
                    sequence_to_layer(owner, s.time - owner.start, s.sequence, seq)
                }
            };
            let inside: Vec<_> = samples
                .iter()
                .filter(|s| s.time >= owner.start && s.time < owner.end())
                .filter_map(|s| in_owner(s).map(|p| (s.time - owner.start, p)))
                .collect();
            let Some(&(t0, p0)) = inside.first() else {
                return Err(format!("le clip {clip_id} n'est pas à l'écran pendant le suivi"));
            };
            let (prop, keys): (&str, Vec<Keyframe>) = if mask.shape == MaskShape::Path {
                let Some(Value::Path(path)) = mask.prop("path", t0) else {
                    return Err(format!("le masque {mask_id} n'a pas de tracé"));
                };
                let keys = inside
                    .iter()
                    .map(|&(t, p)| {
                        let d = sub(p, p0);
                        let moved = path
                            .iter()
                            .map(|v| {
                                let mut v = *v;
                                v.x += d.x;
                                v.y += d.y;
                                v
                            })
                            .collect();
                        key(t, Value::Path(moved))
                    })
                    .collect();
                ("path", keys)
            } else {
                let c0 = match mask.prop("center", t0) {
                    Some(Value::Point(p)) => p,
                    _ => Point { x: 0.0, y: 0.0 },
                };
                ("center", inside.iter().map(|&(t, p)| key(t, Value::Point(add(c0, sub(p, p0))))).collect())
            };
            Ok(vec![Command::SetMaskAnimation { clip_id, mask_id, prop: prop.into(), keys }])
        }
    }
}
