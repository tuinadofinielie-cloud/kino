use crate::model::*;
use crate::props::{check_prop, PropSpec};
use crate::time::{Fps, Time};
use crate::value::{Interp, Keyframe, Param, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Toutes les modifications possibles du projet. Chaque variante est
/// sérialisable : c'est ce qui permet à un agent de l'envoyer en JSON.
/// Tous les temps sont en secondes et alignés sur la grille d'images.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// `width`, `height`, `fps` et `has_audio` viennent de l'analyse du
    /// fichier par l'appelant (le cœur ne lit pas les médias).
    ImportMedia {
        path: String,
        kind: MediaKind,
        #[serde(default)]
        duration: Option<Time>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        fps: Option<Fps>,
        #[serde(default)]
        has_audio: Option<bool>,
    },
    /// Nouvelle séquence ; les réglages absents reprennent ceux de la séquence principale.
    AddSequence {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        fps: Option<Fps>,
        #[serde(default)]
        sample_rate: Option<u32>,
    },
    RemoveSequence {
        sequence_id: Id,
    },
    /// Renomme ou redimensionne une séquence. La cadence ne se change que si elle est vide.
    SetSequence {
        sequence_id: Id,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        fps: Option<Fps>,
    },
    /// Sans `sequence_id`, la piste va dans la séquence principale (la première).
    AddTrack {
        #[serde(default)]
        sequence_id: Option<Id>,
        kind: TrackKind,
        #[serde(default)]
        name: Option<String>,
    },
    RemoveTrack {
        track_id: Id,
    },
    SetTrackFlags {
        track_id: Id,
        #[serde(default)]
        muted: Option<bool>,
        #[serde(default)]
        locked: Option<bool>,
    },
    /// Une seule source parmi `media_id`, `source_sequence_id` et `generator`.
    AddClip {
        track_id: Id,
        #[serde(default)]
        media_id: Option<Id>,
        /// Une autre séquence, jouée comme un clip (précomposition).
        #[serde(default)]
        source_sequence_id: Option<Id>,
        #[serde(default)]
        generator: Option<Generator>,
        start: Time,
        #[serde(default)]
        source_in: Option<Time>,
        #[serde(default)]
        duration: Option<Time>,
    },
    RemoveClip {
        clip_id: Id,
    },
    MoveClip {
        clip_id: Id,
        #[serde(default)]
        track_id: Option<Id>,
        start: Time,
    },
    /// Déplace le bord gauche (`start`) et/ou droit (`end`) du clip.
    /// Le contenu ne glisse pas : rogner à gauche avance `source_in`.
    TrimClip {
        clip_id: Id,
        #[serde(default)]
        start: Option<Time>,
        #[serde(default)]
        end: Option<Time>,
    },
    /// Coupe le clip en deux à l'instant `at` (position sur la timeline).
    SplitClip {
        clip_id: Id,
        at: Time,
    },
    /// `params` : valeurs initiales, de n'importe quel type (voir `Value`).
    AddEffect {
        clip_id: Id,
        kind: String,
        #[serde(default)]
        params: BTreeMap<String, Value>,
    },
    RemoveEffect {
        effect_id: Id,
    },
    /// Valeur fixe ; retire l'animation du paramètre s'il en avait une.
    SetParam {
        effect_id: Id,
        name: String,
        value: Value,
    },
    /// `time` est relatif au début du clip. Seuls un nombre, un point ou une
    /// couleur s'animent, et toutes les clés d'un paramètre ont le même type.
    SetKeyframe {
        effect_id: Id,
        param: String,
        time: Time,
        value: Value,
        #[serde(default)]
        interp: Interp,
    },
    RemoveKeyframe {
        effect_id: Id,
        param: String,
        time: Time,
    },
    /// Vitesse de lecture : 1 normale, 0.5 ralenti, 2 accéléré, négatif à l'envers
    /// (valeur absolue de 0.01 à 100). Par défaut le clip garde le même contenu
    /// et sa durée change ; avec `keep_duration`, c'est la plage de source qui change.
    SetClipSpeed {
        clip_id: Id,
        speed: Speed,
        #[serde(default)]
        keep_duration: bool,
    },
    /// Fixe une propriété du clip (voir `CLIP_PROPS`) ; retire son animation.
    SetClipProp {
        clip_id: Id,
        name: String,
        value: Value,
    },
    /// Image clé sur une propriété du clip ; `time` relatif au début du clip.
    SetClipKeyframe {
        clip_id: Id,
        prop: String,
        time: Time,
        value: Value,
        #[serde(default)]
        interp: Interp,
    },
    RemoveClipKeyframe {
        clip_id: Id,
        prop: String,
        time: Time,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditError(pub String);

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EditError {}

type Res<T> = Result<T, EditError>;

fn err<T>(msg: impl Into<String>) -> Res<T> {
    Err(EditError(msg.into()))
}

/// Ce qu'une source impose à un clip.
struct SourceInfo {
    /// Fin de la source, qu'un clip ne peut pas dépasser ; `None` = pas de limite.
    limit: Option<Time>,
    /// Durée de la source, pour la durée par défaut d'un clip ; `None` = 5 s.
    length: Option<Time>,
    /// La source défile-t-elle ? Sinon (image fixe, générateur) `source_in` ne sert pas.
    timed: bool,
}

/// Position d'une piste : (index de la séquence, index de la piste).
type Pos = (usize, usize);

impl Project {
    fn alloc(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Index d'une séquence ; sans identifiant, la première (la séquence principale).
    fn seq_index(&self, id: Option<Id>) -> Res<usize> {
        match id {
            None => Ok(0),
            Some(id) => self
                .sequences
                .iter()
                .position(|s| s.id == id)
                .ok_or_else(|| EditError(format!("séquence {id} introuvable"))),
        }
    }

    fn track(&self, (si, ti): Pos) -> &Track {
        &self.sequences[si].tracks[ti]
    }

    fn track_mut(&mut self, (si, ti): Pos) -> &mut Track {
        &mut self.sequences[si].tracks[ti]
    }

    fn fps(&self, (si, _): Pos) -> Fps {
        self.sequences[si].settings.fps
    }

    // Les identifiants sont uniques dans tout le projet : celui d'une piste
    // ou d'un clip suffit à retrouver sa séquence.
    fn track_pos(&self, id: Id) -> Res<Pos> {
        for (si, seq) in self.sequences.iter().enumerate() {
            if let Some(ti) = seq.tracks.iter().position(|t| t.id == id) {
                return Ok((si, ti));
            }
        }
        err(format!("piste {id} introuvable"))
    }

    fn unlocked_track(&self, id: Id) -> Res<Pos> {
        let pos = self.track_pos(id)?;
        if self.track(pos).locked {
            return err(format!("piste {id} verrouillée"));
        }
        Ok(pos)
    }

    fn media_by_id(&self, id: Id) -> Res<&Media> {
        self.media.iter().find(|m| m.id == id).ok_or_else(|| EditError(format!("média {id} introuvable")))
    }

    /// (piste, index du clip), en refusant les pistes verrouillées.
    fn locate_clip(&self, id: Id) -> Res<(Pos, usize)> {
        for (si, seq) in self.sequences.iter().enumerate() {
            for (ti, track) in seq.tracks.iter().enumerate() {
                if let Some(ci) = track.clips.iter().position(|c| c.id == id) {
                    if track.locked {
                        return err(format!("piste {} verrouillée", track.id));
                    }
                    return Ok(((si, ti), ci));
                }
            }
        }
        err(format!("clip {id} introuvable"))
    }

    /// L'effet, la durée de son clip et la cadence de sa séquence.
    fn effect_mut(&mut self, id: Id) -> Res<(&mut Effect, Time, Fps)> {
        for seq in &mut self.sequences {
            let fps = seq.settings.fps;
            for track in &mut seq.tracks {
                let locked = track.locked;
                let track_id = track.id;
                for clip in &mut track.clips {
                    let duration = clip.duration;
                    if let Some(e) = clip.effects.iter_mut().find(|e| e.id == id) {
                        if locked {
                            return err(format!("piste {track_id} verrouillée"));
                        }
                        return Ok((e, duration, fps));
                    }
                }
            }
        }
        err(format!("effet {id} introuvable"))
    }

    fn check_free(&self, pos: Pos, start: Time, duration: Time, ignore: Option<Id>) -> Res<()> {
        let end = start + duration;
        match self.track(pos).clips.iter().find(|c| Some(c.id) != ignore && c.start < end && start < c.end()) {
            Some(c) => err(format!(
                "chevauchement avec le clip {} ({:.3}s à {:.3}s)",
                c.id,
                c.start.as_secs(),
                c.end().as_secs()
            )),
            None => Ok(()),
        }
    }

    /// Ce qu'il faut savoir d'une source pour y placer un clip. Échoue si
    /// le média ou la séquence n'existe pas.
    fn source_info(&self, source: Source) -> Res<SourceInfo> {
        Ok(match source {
            Source::Media(id) => {
                let total = self.media_by_id(id)?.duration;
                SourceInfo { limit: total, length: total, timed: total.is_some() }
            }
            Source::Sequence(id) => {
                let si = self.seq_index(Some(id))?;
                // Pas de limite : le contenu d'une séquence peut changer après
                // coup, et au-delà de sa fin elle est simplement vide.
                SourceInfo { limit: None, length: Some(self.sequences[si].duration()), timed: true }
            }
            Source::Generator(_) => SourceInfo { limit: None, length: None, timed: false },
        })
    }

    /// La séquence `from` contient-elle `target`, directement ou par ses séquences imbriquées ?
    fn seq_uses(&self, from: Id, target: Id) -> bool {
        let (mut todo, mut seen) = (vec![from], Vec::new());
        while let Some(id) = todo.pop() {
            // `seen` : un fichier abîmé pourrait contenir une boucle.
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let Some(seq) = self.sequence(id) else { continue };
            for clip in seq.tracks.iter().flat_map(|t| &t.clips) {
                if let Source::Sequence(inner) = clip.source {
                    if inner == target {
                        return true;
                    }
                    todo.push(inner);
                }
            }
        }
        false
    }

    fn check_range(&self, pos: Pos, limit: Option<Time>, start: Time, source_in: Time, duration: Time) -> Res<()> {
        if start < Time::ZERO {
            return err("un clip ne peut pas commencer avant 0");
        }
        if duration <= Time::ZERO {
            return err("la durée du clip doit être positive");
        }
        if source_in < Time::ZERO {
            return err("le clip commencerait avant le début de sa source");
        }
        if let Some(total) = limit {
            // Tolérance d'une image : la durée d'un média tombe rarement sur la grille.
            if source_in + duration > total + self.fps(pos).frame() {
                return err(format!("le clip dépasse la fin du média source ({:.3}s)", total.as_secs()));
            }
        }
        Ok(())
    }

    /// La piste accepte-t-elle cette source ? Message explicite sinon.
    fn check_accepts(&self, pos: Pos, source: Source) -> Res<()> {
        let kind = self.track(pos).kind;
        match source {
            Source::Media(id) => {
                let media = self.media_by_id(id)?;
                if kind.accepts(media) {
                    return Ok(());
                }
                if kind == TrackKind::Audio && media.kind == MediaKind::Video {
                    return err(format!("la vidéo {id} n'a pas de son : elle ne peut pas aller sur une piste audio"));
                }
                err("ce type de média ne va pas sur ce type de piste")
            }
            // Une séquence a une image et un son : elle va sur les deux types
            // de piste, tant qu'elle ne finit pas par se contenir elle-même.
            Source::Sequence(id) => {
                let host = self.sequences[pos.0].id;
                if id == host {
                    return err("une séquence ne peut pas se contenir elle-même");
                }
                if self.seq_uses(id, host) {
                    return err(format!(
                        "boucle refusée : la séquence {id} contient déjà la séquence {host}, qui ne peut donc pas la contenir"
                    ));
                }
                Ok(())
            }
            Source::Generator(_) if kind == TrackKind::Video => Ok(()),
            Source::Generator(_) => err("un générateur (couleur, texte, calque d'effets) va sur une piste vidéo"),
        }
    }

    fn insert_clip(&mut self, pos: Pos, clip: Clip) {
        let clips = &mut self.track_mut(pos).clips;
        let at = clips.partition_point(|c| c.start < clip.start);
        clips.insert(at, clip);
    }

    /// Applique une commande et renvoie les identifiants créés.
    /// Peut laisser le projet à moitié modifié en cas d'erreur : c'est
    /// `Editor` qui garantit l'atomicité en travaillant sur une copie.
    pub(crate) fn apply(&mut self, cmd: &Command) -> Res<Vec<Id>> {
        match cmd {
            Command::ImportMedia { path, kind, duration, width, height, fps, has_audio } => {
                if path.trim().is_empty() {
                    return err("chemin de média vide");
                }
                let duration = match (kind, duration) {
                    (MediaKind::Image, _) => None,
                    (_, Some(d)) if *d > Time::ZERO => Some(*d),
                    _ => return err("la durée du média est requise pour une vidéo ou un son"),
                };
                match (width, height) {
                    (Some(0), _) | (_, Some(0)) => return err("largeur et hauteur doivent être positives"),
                    (Some(_), None) | (None, Some(_)) => return err("donner la largeur et la hauteur ensemble"),
                    _ => {}
                }
                if fps.is_some_and(|f| f.num == 0 || f.den == 0) {
                    return err("cadence invalide (num et den doivent être positifs)");
                }
                let has_audio = match kind {
                    MediaKind::Audio => {
                        if width.is_some() || fps.is_some() {
                            return err("un son n'a ni dimensions ni cadence d'images");
                        }
                        if *has_audio == Some(false) {
                            return err("un fichier son a forcément du son");
                        }
                        Some(true)
                    }
                    MediaKind::Image => {
                        if fps.is_some() {
                            return err("une image fixe n'a pas de cadence");
                        }
                        if *has_audio == Some(true) {
                            return err("une image fixe n'a pas de son");
                        }
                        Some(false)
                    }
                    MediaKind::Video => *has_audio,
                };
                let id = self.alloc();
                self.media.push(Media {
                    id,
                    path: path.clone(),
                    kind: *kind,
                    duration,
                    width: *width,
                    height: *height,
                    fps: *fps,
                    has_audio,
                });
                Ok(vec![id])
            }

            Command::AddSequence { name, width, height, fps, sample_rate } => {
                // Réglages par défaut : ceux de la séquence principale.
                let mut settings = self.sequences[0].settings.clone();
                settings.width = width.unwrap_or(settings.width);
                settings.height = height.unwrap_or(settings.height);
                settings.fps = fps.unwrap_or(settings.fps);
                settings.sample_rate = sample_rate.unwrap_or(settings.sample_rate);
                check_settings(&settings)?;
                if name.as_ref().is_some_and(|n| n.trim().is_empty()) {
                    return err("nom de séquence vide");
                }
                let id = self.alloc();
                let name = name.clone().unwrap_or_else(|| format!("Séquence {}", self.sequences.len() + 1));
                self.sequences.push(Sequence { id, name, settings, tracks: Vec::new() });
                Ok(vec![id])
            }

            Command::RemoveSequence { sequence_id } => {
                let si = self.seq_index(Some(*sequence_id))?;
                if self.sequences.len() == 1 {
                    return err("un projet garde au moins une séquence");
                }
                if let Some(track) = self.sequences[si].tracks.iter().find(|t| t.locked) {
                    return err(format!("piste {} verrouillée", track.id));
                }
                let users = self.sequences.iter().filter(|s| s.id != *sequence_id);
                let mut clips = users.flat_map(|s| &s.tracks).flat_map(|t| &t.clips);
                if let Some(clip) = clips.find(|c| c.source == Source::Sequence(*sequence_id)) {
                    return err(format!(
                        "la séquence {sequence_id} sert de source au clip {} : retire d'abord ce clip",
                        clip.id
                    ));
                }
                self.sequences.remove(si);
                Ok(vec![])
            }

            Command::SetSequence { sequence_id, name, width, height, fps } => {
                let si = self.seq_index(Some(*sequence_id))?;
                let seq = &mut self.sequences[si];
                if let Some(fps) = fps {
                    // Les clips sont alignés sur la grille d'images : changer
                    // la cadence d'une séquence remplie les désalignerait.
                    if *fps != seq.settings.fps && seq.tracks.iter().any(|t| !t.clips.is_empty()) {
                        return err("la cadence ne se change que sur une séquence sans clip");
                    }
                    seq.settings.fps = *fps;
                }
                seq.settings.width = width.unwrap_or(seq.settings.width);
                seq.settings.height = height.unwrap_or(seq.settings.height);
                check_settings(&seq.settings)?;
                if let Some(name) = name {
                    if name.trim().is_empty() {
                        return err("nom de séquence vide");
                    }
                    seq.name = name.clone();
                }
                Ok(vec![])
            }

            Command::AddTrack { sequence_id, kind, name } => {
                let si = self.seq_index(*sequence_id)?;
                let id = self.alloc();
                let tracks = &mut self.sequences[si].tracks;
                let name = name.clone().unwrap_or_else(|| {
                    let n = tracks.iter().filter(|t| t.kind == *kind).count() + 1;
                    format!("{}{n}", if *kind == TrackKind::Video { "V" } else { "A" })
                });
                tracks.push(Track { id, name, kind: *kind, muted: false, locked: false, clips: Vec::new() });
                Ok(vec![id])
            }

            Command::RemoveTrack { track_id } => {
                let (si, ti) = self.unlocked_track(*track_id)?;
                self.sequences[si].tracks.remove(ti);
                Ok(vec![])
            }

            Command::SetTrackFlags { track_id, muted, locked } => {
                let pos = self.track_pos(*track_id)?;
                let track = self.track_mut(pos);
                track.muted = muted.unwrap_or(track.muted);
                track.locked = locked.unwrap_or(track.locked);
                Ok(vec![])
            }

            Command::AddClip { track_id, media_id, source_sequence_id, generator, start, source_in, duration } => {
                let pos = self.unlocked_track(*track_id)?;
                let source = match (media_id, source_sequence_id, generator) {
                    (Some(id), None, None) => Source::Media(*id),
                    (None, Some(id), None) => Source::Sequence(*id),
                    (None, None, Some(generator)) => Source::Generator(*generator),
                    _ => {
                        return err(
                            "indiquer une source, et une seule : `media_id`, `source_sequence_id` ou `generator`",
                        )
                    }
                };
                let fps = self.fps(pos);
                let info = self.source_info(source)?;
                self.check_accepts(pos, source)?;
                let start = fps.snap(*start);
                let source_in = if info.timed { fps.snap(source_in.unwrap_or(Time::ZERO)) } else { Time::ZERO };
                let duration = match (duration, info.length) {
                    (Some(d), _) => fps.snap(*d),
                    (None, Some(total)) => {
                        if let (Source::Sequence(id), true) = (source, total <= source_in) {
                            return err(format!(
                                "la séquence {id} est vide à partir de ce point d'entrée : indiquer `duration`"
                            ));
                        }
                        fps.snap_down(total - source_in)
                    }
                    (None, None) => fps.snap(Time::from_secs(5.0)),
                };
                self.check_range(pos, info.limit, start, source_in, duration)?;
                self.check_free(pos, start, duration, None)?;
                let id = self.alloc();
                self.insert_clip(
                    pos,
                    Clip {
                        id,
                        source,
                        start,
                        duration,
                        source_in,
                        effects: Vec::new(),
                        props: BTreeMap::new(),
                        speed: Speed::NORMAL,
                    },
                );
                Ok(vec![id])
            }

            Command::RemoveClip { clip_id } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                self.track_mut(pos).clips.remove(ci);
                Ok(vec![])
            }

            Command::MoveClip { clip_id, track_id, start } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let target = match track_id {
                    Some(id) => self.unlocked_track(*id)?,
                    None => pos,
                };
                if target.0 != pos.0 {
                    return err("la piste de destination est dans une autre séquence");
                }
                let fps = self.fps(pos);
                let mut clip = self.track_mut(pos).clips.remove(ci);
                let info = self.source_info(clip.source)?;
                self.check_accepts(target, clip.source)?;
                // Une vidéo passée d'une piste vidéo à une piste audio perdrait
                // le sens de sa position ou de son volume : on demande de les retirer.
                let kind = self.track(target).kind;
                if let Some(name) =
                    clip.props.keys().find(|n| !PropSpec::find(n).is_some_and(|p| p.applies(kind, clip.source)))
                {
                    return err(format!(
                        "la propriété `{name}` du clip {} ne va pas sur la piste de destination : remets-la par défaut avant",
                        clip.id
                    ));
                }
                clip.start = fps.snap(*start);
                self.check_range(target, info.limit, clip.start, clip.source_in, clip.span())?;
                self.check_free(target, clip.start, clip.duration, None)?;
                self.insert_clip(target, clip);
                Ok(vec![])
            }

            Command::TrimClip { clip_id, start, end } => {
                if start.is_none() && end.is_none() {
                    return err("indiquer `start` et/ou `end`");
                }
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let fps = self.fps(pos);
                let old = self.track(pos).clips[ci].clone();
                let new_start = start.map_or(old.start, |t| fps.snap(t));
                let new_end = end.map_or(old.end(), |t| fps.snap(t));
                let delta = new_start - old.start;
                let info = self.source_info(old.source)?;
                let duration = new_end - new_start;
                let speed = old.speed;
                // Image fixe ou générateur : rien ne défile, le point d'entrée ne bouge pas.
                // À l'envers, c'est le bord droit qui correspond au début de la plage de source.
                let source_in = if !info.timed {
                    old.source_in
                } else if speed.is_reversed() {
                    old.source_in + speed.scale(old.end() - new_end)
                } else {
                    old.source_in + speed.scale(delta)
                };
                if duration <= Time::ZERO {
                    return err("la durée du clip doit être positive");
                }
                self.check_range(pos, info.limit, new_start, source_in, speed.scale(duration))?;
                self.check_free(pos, new_start, duration, Some(old.id))?;
                let clip = &mut self.track_mut(pos).clips[ci];
                clip.start = new_start;
                clip.duration = duration;
                clip.source_in = source_in;
                // Les animations restent accrochées au contenu, pas au bord du clip.
                shift_keyframes(clip, delta);
                Ok(vec![])
            }

            Command::SplitClip { clip_id, at } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let at = self.fps(pos).snap(*at);
                let (start, end) = (self.track(pos).clips[ci].start, self.track(pos).clips[ci].end());
                if at <= start || at >= end {
                    return err(format!(
                        "le point de coupe doit être strictement entre {:.3}s et {:.3}s",
                        start.as_secs(),
                        end.as_secs()
                    ));
                }
                let offset = at - start;
                let mut right = self.track(pos).clips[ci].clone();
                let timed = self.source_info(right.source)?.timed;
                let (speed, source_in) = (right.speed, right.source_in);
                // Points d'entrée des deux moitiés. À l'envers, la moitié gauche
                // montre le haut de la plage de source, la droite le bas.
                let (left_in, right_in) = if !timed {
                    (source_in, source_in)
                } else if speed.is_reversed() {
                    (source_in + speed.scale(end - at), source_in)
                } else {
                    (source_in, source_in + speed.scale(offset))
                };
                right.id = self.alloc();
                right.start = at;
                right.duration = end - at;
                right.source_in = right_in;
                for effect in &mut right.effects {
                    effect.id = self.alloc();
                }
                shift_keyframes(&mut right, offset);
                let new_id = right.id;
                let clips = &mut self.track_mut(pos).clips;
                clips[ci].duration = offset;
                clips[ci].source_in = left_in;
                clips.insert(ci + 1, right);
                Ok(vec![new_id])
            }

            Command::AddEffect { clip_id, kind, params } => {
                if kind.trim().is_empty() {
                    return err("nom d'effet vide");
                }
                for value in params.values() {
                    value.check().map_err(EditError)?;
                }
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let id = self.alloc();
                let params = params.iter().map(|(k, v)| (k.clone(), Param::Static(v.clone()))).collect();
                self.track_mut(pos).clips[ci].effects.push(Effect { id, kind: kind.clone(), params });
                Ok(vec![id])
            }

            Command::RemoveEffect { effect_id } => {
                self.effect_mut(*effect_id)?;
                for clip in self.sequences.iter_mut().flat_map(|s| &mut s.tracks).flat_map(|t| &mut t.clips) {
                    clip.effects.retain(|e| e.id != *effect_id);
                }
                Ok(vec![])
            }

            Command::SetParam { effect_id, name, value } => {
                value.check().map_err(EditError)?;
                let (effect, _, _) = self.effect_mut(*effect_id)?;
                effect.params.insert(name.clone(), Param::Static(value.clone()));
                Ok(vec![])
            }

            Command::SetKeyframe { effect_id, param, time, value, interp } => {
                value.check().map_err(EditError)?;
                interp.check().map_err(EditError)?;
                let (effect, clip_duration, fps) = self.effect_mut(*effect_id)?;
                let time = fps.snap(*time);
                check_key_time(time, clip_duration)?;
                let key = Keyframe { time, value: value.clone(), interp: *interp };
                effect
                    .params
                    .entry(param.clone())
                    .or_insert_with(|| Param::Animated(Vec::new()))
                    .set_key(param, key)
                    .map_err(EditError)?;
                Ok(vec![])
            }

            Command::RemoveKeyframe { effect_id, param, time } => {
                let (effect, _, fps) = self.effect_mut(*effect_id)?;
                remove_key(&mut effect.params, "paramètre", param, fps.snap(*time))?;
                Ok(vec![])
            }

            Command::SetClipSpeed { clip_id, speed, keep_duration } => {
                let abs = speed.0.unsigned_abs();
                if abs < Speed::MIN.0 as u64 || abs > Speed::MAX.0 as u64 {
                    return err("la vitesse doit être entre 0.01 et 100, ou entre -100 et -0.01 pour lire à l'envers");
                }
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let fps = self.fps(pos);
                let mut clip = self.track(pos).clips[ci].clone();
                let info = self.source_info(clip.source)?;
                if !info.timed {
                    return err("une image fixe ou un générateur ne défile pas : pas de vitesse à régler");
                }
                if !keep_duration {
                    // Même contenu, autre durée.
                    clip.duration = fps.snap(speed.duration_for(clip.span()));
                    if clip.duration <= Time::ZERO {
                        return err("le clip deviendrait plus court qu'une image");
                    }
                }
                clip.speed = *speed;
                self.check_range(pos, info.limit, clip.start, clip.source_in, clip.span())?;
                self.check_free(pos, clip.start, clip.duration, Some(clip.id))?;
                self.track_mut(pos).clips[ci] = clip;
                Ok(vec![])
            }

            Command::SetClipProp { clip_id, name, value } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let kind = self.track(pos).kind;
                let clip = &mut self.track_mut(pos).clips[ci];
                check_prop(name, kind, clip.source, value).map_err(EditError)?;
                clip.props.insert(name.clone(), Param::Static(value.clone()));
                Ok(vec![])
            }

            Command::SetClipKeyframe { clip_id, prop, time, value, interp } => {
                interp.check().map_err(EditError)?;
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let (kind, fps) = (self.track(pos).kind, self.fps(pos));
                let clip = &mut self.track_mut(pos).clips[ci];
                check_prop(prop, kind, clip.source, value).map_err(EditError)?;
                let time = fps.snap(*time);
                check_key_time(time, clip.duration)?;
                let key = Keyframe { time, value: value.clone(), interp: *interp };
                // Une propriété jamais changée part de sa valeur par défaut, fixe.
                clip.props
                    .entry(prop.clone())
                    .or_insert_with(|| Param::Animated(Vec::new()))
                    .set_key(prop, key)
                    .map_err(EditError)?;
                Ok(vec![])
            }

            Command::RemoveClipKeyframe { clip_id, prop, time } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let fps = self.fps(pos);
                remove_key(&mut self.track_mut(pos).clips[ci].props, "propriété", prop, fps.snap(*time))?;
                Ok(vec![])
            }
        }
    }
}

fn check_settings(s: &Settings) -> Res<()> {
    if s.width == 0 || s.height == 0 {
        return err("largeur et hauteur de séquence doivent être positives");
    }
    if s.fps.num == 0 || s.fps.den == 0 {
        return err("cadence invalide (num et den doivent être positifs)");
    }
    if s.sample_rate == 0 {
        return err("fréquence d'échantillonnage nulle");
    }
    Ok(())
}

/// Recule toutes les images clés de `by` (le début du clip a avancé d'autant).
/// Une image clé doit tomber dans le clip.
fn check_key_time(time: Time, clip_duration: Time) -> Res<()> {
    if time < Time::ZERO || time > clip_duration {
        return err(format!(
            "l'image clé doit être entre 0 et {:.3}s (relatif au début du clip)",
            clip_duration.as_secs()
        ));
    }
    Ok(())
}

/// Retire la clé à l'instant `time` ; la dernière clé retirée laisse sa valeur, fixe.
fn remove_key(params: &mut BTreeMap<String, Param>, what: &str, name: &str, time: Time) -> Res<()> {
    let Some(Param::Animated(keys)) = params.get_mut(name) else {
        return err(format!("{what} `{name}` non animé"));
    };
    let Some(i) = keys.iter().position(|k| k.time == time) else {
        return err(format!("aucune image clé à {:.3}s", time.as_secs()));
    };
    let removed = keys.remove(i);
    if keys.is_empty() {
        params.insert(name.into(), Param::Static(removed.value));
    }
    Ok(())
}

fn shift_keyframes(clip: &mut Clip, by: Time) {
    let effect_params = clip.effects.iter_mut().flat_map(|e| e.params.values_mut());
    for param in effect_params.chain(clip.props.values_mut()) {
        if let Param::Animated(keys) = param {
            for key in keys {
                key.time = key.time - by;
            }
        }
    }
}
