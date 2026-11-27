//! Le montage à la souris, sans dessin : ce qu'un geste sur la timeline
//! devient en commandes. Le panneau ([`crate::timeline_ui`]) suit le geste et
//! montre l'aperçu ; ces fonctions disent où les clips iraient et préparent
//! le lot envoyé à la session (un geste = un seul undo). Le cœur revérifie
//! tout : un lot refusé ne change rien et son message s'affiche.

use kino_core::{Clip, Command, Fps, Id, MediaKind, Project, Sequence, Source, Time, Track, TrackKind};
use std::collections::BTreeSet;

/// Bord d'un clip saisi pour le rogner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// La piste (indice dans `sequence.tracks`) et le clip `id`.
pub fn locate(sequence: &Sequence, id: Id) -> Option<(usize, &Clip)> {
    sequence.tracks.iter().enumerate().find_map(|(ti, t)| t.clips.iter().find(|c| c.id == id).map(|c| (ti, c)))
}

/// Les clips du groupe de liaison de `id` (lui seul s'il n'est pas lié).
pub fn group(sequence: &Sequence, id: Id) -> Vec<Id> {
    match locate(sequence, id).and_then(|(_, c)| c.link) {
        Some(link) => clips(sequence).filter(|(_, c)| c.link == Some(link)).map(|(_, c)| c.id).collect(),
        None => vec![id],
    }
}

/// `ids` et tous les clips qui leur sont liés.
pub fn with_groups(sequence: &Sequence, ids: impl IntoIterator<Item = Id>) -> BTreeSet<Id> {
    ids.into_iter().flat_map(|id| group(sequence, id)).collect()
}

fn clips(sequence: &Sequence) -> impl Iterator<Item = (&Track, &Clip)> {
    sequence.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t, c)))
}

/// Un clip par groupe de liaison : celui qu'on envoie au cœur (les autres
/// suivent). `prefer` est pris s'il fait partie d'un groupe.
fn representatives(sequence: &Sequence, ids: &BTreeSet<Id>, prefer: Option<Id>) -> Vec<Id> {
    let mut seen = BTreeSet::new();
    let mut reps = Vec::new();
    let ordered = prefer.filter(|p| ids.contains(p)).into_iter().chain(ids.iter().copied());
    for id in ordered {
        if seen.contains(&id) || locate(sequence, id).is_none() {
            continue;
        }
        seen.extend(group(sequence, id));
        reps.push(id);
    }
    reps
}

/// Les instants où un bord s'aimante : 0, la tête de lecture, les bords des
/// clips qui ne bougent pas, les repères de la séquence.
pub fn snap_targets(sequence: &Sequence, moving: &BTreeSet<Id>, playhead: Time) -> Vec<Time> {
    let mut targets = vec![Time::ZERO, playhead];
    for (_, clip) in clips(sequence).filter(|(_, c)| !moving.contains(&c.id)) {
        targets.extend([clip.start, clip.end()]);
    }
    for marker in &sequence.markers {
        targets.extend([marker.time, marker.time + marker.duration]);
    }
    targets
}

/// Le décalage qui pose le bord le plus proche d'une cible, si l'écart est
/// d'au plus `threshold`.
pub fn snap_shift(edges: &[Time], targets: &[Time], threshold: Time) -> Option<Time> {
    edges
        .iter()
        .flat_map(|&e| targets.iter().map(move |&t| t - e))
        .filter(|d| d.0.abs() <= threshold.0)
        .min_by_key(|d| d.0.abs())
}

/// Le décalage d'un déplacement : calé sur les images, aimanté si
/// `magnet = Some((cibles, seuil))`, et sans clip avant 0.
pub fn move_delta(sequence: &Sequence, moving: &BTreeSet<Id>, raw: Time, magnet: Option<(&[Time], Time)>) -> Time {
    let fps = sequence.settings.fps;
    let mut delta = fps.snap(raw);
    let moved: Vec<&Clip> = clips(sequence).filter(|(_, c)| moving.contains(&c.id)).map(|(_, c)| c).collect();
    if let Some((targets, threshold)) = magnet {
        let edges: Vec<Time> = moved.iter().flat_map(|c| [c.start + delta, c.end() + delta]).collect();
        if let Some(shift) = snap_shift(&edges, targets, threshold) {
            delta = delta + shift;
        }
    }
    let earliest = moved.iter().map(|c| c.start).min().unwrap_or(Time::ZERO);
    delta.max(Time::ZERO - earliest)
}

/// La piste à `shift` lignes de `track` à l'écran (`rows` : indices des
/// pistes de haut en bas), si elle est du même type et pas verrouillée.
pub fn shifted_track(sequence: &Sequence, rows: &[usize], track: usize, shift: i32) -> Option<usize> {
    let at = rows.iter().position(|&r| r == track)? as i32 + shift;
    let target = *rows.get(usize::try_from(at).ok()?)?;
    let (from, to) = (&sequence.tracks[track], &sequence.tracks[target]);
    (from.kind == to.kind && !to.locked).then_some(target)
}

/// Les commandes qui déplacent `moving` de `delta`, et le clip `anchor` (avec
/// son groupe) sur la piste `anchor_track` s'il change de piste. Ordonnées
/// pour que les clips déplacés ne se heurtent pas entre eux en chemin.
pub fn move_commands(
    sequence: &Sequence,
    moving: &BTreeSet<Id>,
    anchor: Id,
    delta: Time,
    anchor_track: Option<usize>,
) -> Vec<Command> {
    let mut reps = representatives(sequence, moving, Some(anchor));
    let span = |id: Id| {
        let ids = group(sequence, id);
        let members: Vec<&Clip> = ids.iter().filter_map(|&i| locate(sequence, i).map(|(_, c)| c)).collect();
        let start = members.iter().map(|c| c.start).min().unwrap_or(Time::ZERO);
        let end = members.iter().map(|c| c.end()).max().unwrap_or(Time::ZERO);
        (start, end)
    };
    // Vers la droite : le plus à droite d'abord ; vers la gauche : l'inverse.
    if delta > Time::ZERO {
        reps.sort_by_key(|&id| std::cmp::Reverse(span(id).1));
    } else {
        reps.sort_by_key(|&id| span(id).0);
    }
    reps.into_iter()
        .filter_map(|id| {
            let (ti, clip) = locate(sequence, id)?;
            let track_id = match anchor_track {
                Some(target) if id == anchor && target != ti => Some(sequence.tracks[target].id),
                _ => None,
            };
            if delta == Time::ZERO && track_id.is_none() {
                return None;
            }
            Some(Command::MoveClip { clip_id: id, track_id, start: clip.start + delta })
        })
        .collect()
}

/// Longueur de la source d'un clip, s'il ne peut pas la dépasser.
fn source_length(project: &Project, clip: &Clip) -> Option<Time> {
    match clip.source {
        Source::Media(id) => project.media(id).filter(|m| m.kind != MediaKind::Image).and_then(|m| m.duration),
        Source::Sequence(id) => project.sequence(id).map(Sequence::duration),
        Source::Generator(_) => None,
    }
}

/// Jusqu'où le bord `edge` du clip `id` peut aller : ses voisins sur la
/// piste, 0, une image de durée au moins, et la source disponible.
pub fn trim_bounds(project: &Project, sequence: &Sequence, id: Id, edge: Edge) -> Option<(Time, Time)> {
    let (ti, clip) = locate(sequence, id)?;
    let track = &sequence.tracks[ti];
    let frame = sequence.settings.fps.frame();
    let index = track.clips.iter().position(|c| c.id == id)?;
    let previous_end = index.checked_sub(1).map_or(Time::ZERO, |i| track.clips[i].end());
    let next_start = track.clips.get(index + 1).map(|c| c.start);
    let source = source_length(project, clip);
    // Source restante avant le début et après la fin, en temps de timeline.
    let (before, after) = match source {
        Some(length) => {
            let tail = (length - clip.source_in - clip.span()).max(Time::ZERO);
            let (head, tail) = if clip.speed.is_reversed() { (tail, clip.source_in) } else { (clip.source_in, tail) };
            (Some(clip.speed.duration_for(head)), Some(clip.speed.duration_for(tail)))
        }
        None => (None, None),
    };
    Some(match edge {
        Edge::Start => {
            let mut min = previous_end;
            if let Some(before) = before {
                min = min.max(clip.start - before);
            }
            (min, clip.end() - frame)
        }
        Edge::End => {
            let mut max = next_start.unwrap_or(Time(i64::MAX / 4));
            if let Some(after) = after {
                max = max.min(clip.end() + after);
            }
            (clip.start + frame, max)
        }
    })
}

/// Le nouvel instant du bord saisi : calé sur les images, aimanté, borné.
pub fn trim_to(
    project: &Project,
    sequence: &Sequence,
    id: Id,
    edge: Edge,
    raw: Time,
    magnet: Option<(&[Time], Time)>,
) -> Option<Time> {
    let (min, max) = trim_bounds(project, sequence, id, edge)?;
    let fps: Fps = sequence.settings.fps;
    let mut at = fps.snap(raw);
    if let Some(shift) = magnet.and_then(|(targets, threshold)| snap_shift(&[at], targets, threshold)) {
        at = at + shift;
    }
    Some(at.clamp(min, max.max(min)))
}

pub fn trim_command(id: Id, edge: Edge, at: Time) -> Command {
    match edge {
        Edge::Start => Command::TrimClip { clip_id: id, start: Some(at), end: None },
        Edge::End => Command::TrimClip { clip_id: id, start: None, end: Some(at) },
    }
}

/// Couper à la tête de lecture : les clips choisis qui la chevauchent, ou,
/// sans choix, tous ceux des pistes non verrouillées. Un clip par groupe lié.
pub fn split_commands(sequence: &Sequence, selection: &BTreeSet<Id>, playhead: Time) -> Vec<Command> {
    let under: BTreeSet<Id> = clips(sequence)
        .filter(|(t, c)| !t.locked && c.start < playhead && playhead < c.end())
        .filter(|(_, c)| selection.is_empty() || selection.contains(&c.id))
        .map(|(_, c)| c.id)
        .collect();
    representatives(sequence, &under, None)
        .into_iter()
        .map(|clip_id| Command::SplitClip { clip_id, at: playhead })
        .collect()
}

/// L'arrêt sur image à la tête de lecture : sur le clip vidéo choisi sous la
/// tête, ou à défaut celui de la piste vidéo la plus haute (celui qu'on voit).
/// Un seul : deux arrêts feraient reculer la suite deux fois. Le cœur refuse
/// une image fixe ou un générateur, avec un message.
pub fn freeze_command(sequence: &Sequence, selection: &BTreeSet<Id>, playhead: Time) -> Option<Command> {
    clips(sequence)
        .filter(|(t, c)| t.kind == TrackKind::Video && !t.locked && c.start <= playhead && playhead < c.end())
        .filter(|(_, c)| selection.is_empty() || selection.contains(&c.id))
        .last()
        .map(|(_, c)| Command::FreezeFrame { clip_id: c.id, at: playhead, duration: None, all_tracks: false })
}

/// Refermer le trou laissé par `id` (et son groupe) sur ses seules pistes
/// désynchroniserait-il un clip qui glisse de son lié sur une autre piste ?
/// Alors il faut refermer sur toutes les pistes non verrouillées.
pub fn ripple_needs_all_tracks(sequence: &Sequence, id: Id) -> bool {
    let members = group(sequence, id);
    let placed: Vec<(usize, &Clip)> = members.iter().filter_map(|&m| locate(sequence, m)).collect();
    let tracks: BTreeSet<usize> = placed.iter().map(|(t, _)| *t).collect();
    let gap = placed.iter().map(|(_, c)| c.start).min().unwrap_or(Time::ZERO);
    tracks
        .iter()
        .flat_map(|&t| sequence.tracks[t].clips.iter())
        .filter(|c| c.start >= gap && !members.contains(&c.id))
        .any(|c| {
            group(sequence, c.id)
                .iter()
                .any(|&other| locate(sequence, other).is_some_and(|(t, _)| !tracks.contains(&t)))
        })
}

/// Supprimer la sélection ; avec `ripple`, refermer les trous : sur les pistes
/// des clips supprimés, ou sur toutes si des clips liés le demandent (voir
/// [`ripple_needs_all_tracks`]). Du dernier clip au premier, pour que chaque
/// fermeture ne déplace pas les suivants.
pub fn delete_commands(sequence: &Sequence, selection: &BTreeSet<Id>, ripple: bool) -> Vec<Command> {
    let mut reps = representatives(sequence, selection, None);
    reps.sort_by_key(|&id| std::cmp::Reverse(locate(sequence, id).map_or(Time::ZERO, |(_, c)| c.start)));
    reps.into_iter()
        .map(|clip_id| {
            if ripple {
                Command::RippleDelete { clip_id, all_tracks: ripple_needs_all_tracks(sequence, clip_id) }
            } else {
                Command::RemoveClip { clip_id }
            }
        })
        .collect()
}

/// Poser le média `media_id` à `start` sur la piste `track` (indice). Une
/// vidéo avec du son emporte son son, lié, sur la première piste audio libre.
/// `None` si le média ne va pas sur cette piste (un son sur une piste vidéo…).
pub fn drop_command(
    project: &Project,
    sequence: &Sequence,
    media_id: Id,
    track: usize,
    start: Time,
) -> Option<Command> {
    let media = project.media(media_id)?;
    let target = sequence.tracks.get(track)?;
    if target.locked || !target.kind.accepts(media) {
        return None;
    }
    let audio_track_id =
        (target.kind == TrackKind::Video && media.kind == MediaKind::Video && media.has_audio == Some(true))
            .then(|| sequence.tracks.iter().find(|t| t.kind == TrackKind::Audio && !t.locked).map(|t| t.id))
            .flatten();
    Some(Command::AddClip {
        track_id: target.id,
        media_id: Some(media_id),
        source_sequence_id: None,
        generator: None,
        start: sequence.settings.fps.snap(start).max(Time::ZERO),
        source_in: None,
        duration: None,
        audio_track_id,
    })
}

/// Durée d'un clip tout juste posé depuis ce média (5 s pour une image, comme le cœur).
pub fn drop_duration(project: &Project, media_id: Id) -> Time {
    project
        .media(media_id)
        .and_then(|m| m.duration.filter(|_| m.kind != MediaKind::Image))
        .unwrap_or(Time::from_secs(5.0))
}

/// Ajouter une piste vidéo ou audio, nommée V2, A3…
pub fn add_track_command(sequence: &Sequence, kind: TrackKind) -> Command {
    let count = sequence.tracks.iter().filter(|t| t.kind == kind).count();
    let letter = if kind == TrackKind::Video { "V" } else { "A" };
    Command::AddTrack { sequence_id: Some(sequence.id), kind, name: Some(format!("{letter}{}", count + 1)) }
}
