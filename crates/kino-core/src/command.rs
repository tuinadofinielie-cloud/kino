use crate::model::*;
use crate::time::{Fps, Time};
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
    AddTrack {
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
    AddClip {
        track_id: Id,
        media_id: Id,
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
    AddEffect {
        clip_id: Id,
        kind: String,
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
    RemoveEffect {
        effect_id: Id,
    },
    SetParam {
        effect_id: Id,
        name: String,
        value: f64,
    },
    /// `time` est relatif au début du clip.
    SetKeyframe {
        effect_id: Id,
        param: String,
        time: Time,
        value: f64,
        #[serde(default)]
        interp: Interp,
    },
    RemoveKeyframe {
        effect_id: Id,
        param: String,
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

impl Project {
    fn alloc(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn track_index(&self, id: Id) -> Res<usize> {
        self.tracks.iter().position(|t| t.id == id).ok_or_else(|| EditError(format!("piste {id} introuvable")))
    }

    fn unlocked_track(&self, id: Id) -> Res<usize> {
        let ti = self.track_index(id)?;
        if self.tracks[ti].locked {
            return err(format!("piste {id} verrouillée"));
        }
        Ok(ti)
    }

    fn media_by_id(&self, id: Id) -> Res<&Media> {
        self.media.iter().find(|m| m.id == id).ok_or_else(|| EditError(format!("média {id} introuvable")))
    }

    /// (index piste, index clip), en refusant les pistes verrouillées.
    fn locate_clip(&self, id: Id) -> Res<(usize, usize)> {
        for (ti, track) in self.tracks.iter().enumerate() {
            if let Some(ci) = track.clips.iter().position(|c| c.id == id) {
                if track.locked {
                    return err(format!("piste {} verrouillée", track.id));
                }
                return Ok((ti, ci));
            }
        }
        err(format!("clip {id} introuvable"))
    }

    fn effect_mut(&mut self, id: Id) -> Res<(&mut Effect, Time)> {
        for track in &mut self.tracks {
            let locked = track.locked;
            let track_id = track.id;
            for clip in &mut track.clips {
                let duration = clip.duration;
                if let Some(e) = clip.effects.iter_mut().find(|e| e.id == id) {
                    if locked {
                        return err(format!("piste {track_id} verrouillée"));
                    }
                    return Ok((e, duration));
                }
            }
        }
        err(format!("effet {id} introuvable"))
    }

    fn check_free(&self, ti: usize, start: Time, duration: Time, ignore: Option<Id>) -> Res<()> {
        let end = start + duration;
        match self.tracks[ti].clips.iter().find(|c| Some(c.id) != ignore && c.start < end && start < c.end()) {
            Some(c) => err(format!(
                "chevauchement avec le clip {} ({:.3}s à {:.3}s)",
                c.id,
                c.start.as_secs(),
                c.end().as_secs()
            )),
            None => Ok(()),
        }
    }

    fn check_range(&self, media: &Media, start: Time, source_in: Time, duration: Time) -> Res<()> {
        if start < Time::ZERO {
            return err("un clip ne peut pas commencer avant 0");
        }
        if duration <= Time::ZERO {
            return err("la durée du clip doit être positive");
        }
        if source_in < Time::ZERO {
            return err("le clip commencerait avant le début du média source");
        }
        if let Some(total) = media.duration {
            // Tolérance d'une image : la durée d'un média tombe rarement sur la grille.
            if source_in + duration > total + self.settings.fps.frame() {
                return err(format!("le clip dépasse la fin du média source ({:.3}s)", total.as_secs()));
            }
        }
        Ok(())
    }

    /// Le type de piste accepte-t-il ce média ? Message explicite sinon.
    fn check_accepts(&self, ti: usize, media: &Media) -> Res<()> {
        let kind = self.tracks[ti].kind;
        if kind.accepts(media) {
            return Ok(());
        }
        if kind == TrackKind::Audio && media.kind == MediaKind::Video {
            return err(format!("la vidéo {} n'a pas de son : elle ne peut pas aller sur une piste audio", media.id));
        }
        err("ce type de média ne va pas sur ce type de piste")
    }

    fn insert_clip(&mut self, ti: usize, clip: Clip) {
        let clips = &mut self.tracks[ti].clips;
        let at = clips.partition_point(|c| c.start < clip.start);
        clips.insert(at, clip);
    }

    /// Applique une commande et renvoie les identifiants créés.
    /// Peut laisser le projet à moitié modifié en cas d'erreur : c'est
    /// `Editor` qui garantit l'atomicité en travaillant sur une copie.
    pub(crate) fn apply(&mut self, cmd: &Command) -> Res<Vec<Id>> {
        let fps = self.settings.fps;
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

            Command::AddTrack { kind, name } => {
                let id = self.alloc();
                let name = name.clone().unwrap_or_else(|| {
                    let n = self.tracks.iter().filter(|t| t.kind == *kind).count() + 1;
                    format!("{}{n}", if *kind == TrackKind::Video { "V" } else { "A" })
                });
                self.tracks.push(Track { id, name, kind: *kind, muted: false, locked: false, clips: Vec::new() });
                Ok(vec![id])
            }

            Command::RemoveTrack { track_id } => {
                let ti = self.unlocked_track(*track_id)?;
                self.tracks.remove(ti);
                Ok(vec![])
            }

            Command::SetTrackFlags { track_id, muted, locked } => {
                let ti = self.track_index(*track_id)?;
                let track = &mut self.tracks[ti];
                track.muted = muted.unwrap_or(track.muted);
                track.locked = locked.unwrap_or(track.locked);
                Ok(vec![])
            }

            Command::AddClip { track_id, media_id, start, source_in, duration } => {
                let ti = self.unlocked_track(*track_id)?;
                let media = self.media_by_id(*media_id)?.clone();
                self.check_accepts(ti, &media)?;
                let start = fps.snap(*start);
                let source_in = fps.snap(source_in.unwrap_or(Time::ZERO));
                let duration = match (duration, media.duration) {
                    (Some(d), _) => fps.snap(*d),
                    (None, Some(total)) => fps.snap_down(total - source_in),
                    (None, None) => fps.snap(Time::from_secs(5.0)),
                };
                self.check_range(&media, start, source_in, duration)?;
                self.check_free(ti, start, duration, None)?;
                let id = self.alloc();
                self.insert_clip(ti, Clip { id, media_id: media.id, start, duration, source_in, effects: Vec::new() });
                Ok(vec![id])
            }

            Command::RemoveClip { clip_id } => {
                let (ti, ci) = self.locate_clip(*clip_id)?;
                self.tracks[ti].clips.remove(ci);
                Ok(vec![])
            }

            Command::MoveClip { clip_id, track_id, start } => {
                let (ti, ci) = self.locate_clip(*clip_id)?;
                let target = match track_id {
                    Some(id) => self.unlocked_track(*id)?,
                    None => ti,
                };
                let mut clip = self.tracks[ti].clips.remove(ci);
                let media = self.media_by_id(clip.media_id)?.clone();
                self.check_accepts(target, &media)?;
                clip.start = fps.snap(*start);
                self.check_range(&media, clip.start, clip.source_in, clip.duration)?;
                self.check_free(target, clip.start, clip.duration, None)?;
                self.insert_clip(target, clip);
                Ok(vec![])
            }

            Command::TrimClip { clip_id, start, end } => {
                if start.is_none() && end.is_none() {
                    return err("indiquer `start` et/ou `end`");
                }
                let (ti, ci) = self.locate_clip(*clip_id)?;
                let old = self.tracks[ti].clips[ci].clone();
                let new_start = start.map_or(old.start, |t| fps.snap(t));
                let new_end = end.map_or(old.end(), |t| fps.snap(t));
                let delta = new_start - old.start;
                let (duration, source_in) = (new_end - new_start, old.source_in + delta);
                let media = self.media_by_id(old.media_id)?.clone();
                if media.duration.is_none() {
                    // Image fixe : pas de contrainte de source.
                    self.check_range(&media, new_start, Time::ZERO, duration)?;
                } else {
                    self.check_range(&media, new_start, source_in, duration)?;
                }
                self.check_free(ti, new_start, duration, Some(old.id))?;
                let clip = &mut self.tracks[ti].clips[ci];
                clip.start = new_start;
                clip.duration = duration;
                if media.duration.is_some() {
                    clip.source_in = source_in;
                }
                // Les animations restent accrochées au contenu, pas au bord du clip.
                shift_keyframes(clip, delta);
                Ok(vec![])
            }

            Command::SplitClip { clip_id, at } => {
                let (ti, ci) = self.locate_clip(*clip_id)?;
                let at = fps.snap(*at);
                let (start, end) = (self.tracks[ti].clips[ci].start, self.tracks[ti].clips[ci].end());
                if at <= start || at >= end {
                    return err(format!(
                        "le point de coupe doit être strictement entre {:.3}s et {:.3}s",
                        start.as_secs(),
                        end.as_secs()
                    ));
                }
                let offset = at - start;
                let mut right = self.tracks[ti].clips[ci].clone();
                right.id = self.alloc();
                right.start = at;
                right.duration = end - at;
                right.source_in = right.source_in + offset;
                for effect in &mut right.effects {
                    effect.id = self.alloc();
                }
                shift_keyframes(&mut right, offset);
                let new_id = right.id;
                self.tracks[ti].clips[ci].duration = offset;
                self.tracks[ti].clips.insert(ci + 1, right);
                Ok(vec![new_id])
            }

            Command::AddEffect { clip_id, kind, params } => {
                if kind.trim().is_empty() {
                    return err("nom d'effet vide");
                }
                if params.values().any(|v| !v.is_finite()) {
                    return err("valeur de paramètre invalide");
                }
                let (ti, ci) = self.locate_clip(*clip_id)?;
                let id = self.alloc();
                let params = params.iter().map(|(k, v)| (k.clone(), Param::Static(*v))).collect();
                self.tracks[ti].clips[ci].effects.push(Effect { id, kind: kind.clone(), params });
                Ok(vec![id])
            }

            Command::RemoveEffect { effect_id } => {
                self.effect_mut(*effect_id)?;
                for clip in self.tracks.iter_mut().flat_map(|t| &mut t.clips) {
                    clip.effects.retain(|e| e.id != *effect_id);
                }
                Ok(vec![])
            }

            Command::SetParam { effect_id, name, value } => {
                if !value.is_finite() {
                    return err("valeur de paramètre invalide");
                }
                let (effect, _) = self.effect_mut(*effect_id)?;
                effect.params.insert(name.clone(), Param::Static(*value));
                Ok(vec![])
            }

            Command::SetKeyframe { effect_id, param, time, value, interp } => {
                if !value.is_finite() {
                    return err("valeur de paramètre invalide");
                }
                let time = fps.snap(*time);
                let (effect, clip_duration) = self.effect_mut(*effect_id)?;
                if time < Time::ZERO || time > clip_duration {
                    return err(format!(
                        "l'image clé doit être entre 0 et {:.3}s (relatif au début du clip)",
                        clip_duration.as_secs()
                    ));
                }
                let key = Keyframe { time, value: *value, interp: *interp };
                match effect.params.get_mut(param) {
                    Some(Param::Animated(keys)) => {
                        keys.retain(|k| k.time != time);
                        let at = keys.partition_point(|k| k.time < time);
                        keys.insert(at, key);
                    }
                    _ => {
                        effect.params.insert(param.clone(), Param::Animated(vec![key]));
                    }
                }
                Ok(vec![])
            }

            Command::RemoveKeyframe { effect_id, param, time } => {
                let time = fps.snap(*time);
                let (effect, _) = self.effect_mut(*effect_id)?;
                let Some(Param::Animated(keys)) = effect.params.get_mut(param) else {
                    return err(format!("le paramètre `{param}` n'est pas animé"));
                };
                let Some(i) = keys.iter().position(|k| k.time == time) else {
                    return err(format!("aucune image clé à {:.3}s", time.as_secs()));
                };
                let removed = keys.remove(i);
                if keys.is_empty() {
                    effect.params.insert(param.clone(), Param::Static(removed.value));
                }
                Ok(vec![])
            }
        }
    }
}

/// Recule toutes les images clés de `by` (le début du clip a avancé d'autant).
fn shift_keyframes(clip: &mut Clip, by: Time) {
    for param in clip.effects.iter_mut().flat_map(|e| e.params.values_mut()) {
        if let Param::Animated(keys) = param {
            for key in keys {
                key.time = key.time - by;
            }
        }
    }
}
