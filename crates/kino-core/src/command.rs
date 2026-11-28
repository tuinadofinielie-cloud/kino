use crate::model::*;
use crate::props::{check_mask_prop, check_prop, PropSpec};
use crate::time::{Fps, Time};
use crate::value::{Color, Interp, Keyframe, Param, Point, Value};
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
    /// Le fichier d'un média a changé de place, ou on le remplace : nouveau
    /// chemin et, si l'appelant les a relus, ses nouveaux faits (les absents
    /// restent). Refusé si un clip qui s'en sert n'y tient plus.
    RelinkMedia {
        media_id: Id,
        path: String,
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
    /// Change la place d'une piste dans sa séquence : `index` 0 = tout en bas (les pistes vidéo du dessus
    /// recouvrent celles du dessous). Le contenu ne change pas.
    MoveTrack {
        track_id: Id,
        index: usize,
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
        /// Pose aussi le son de la vidéo (ou de la séquence) sur cette piste audio,
        /// au même endroit, et lie les deux clips. Renvoie alors [image, son].
        #[serde(default)]
        audio_track_id: Option<Id>,
    },
    /// Comme `AddClip`, mais pousse vers la droite ce qui se trouve à partir
    /// de `start` sur la piste (et la piste du son), ou sur toutes les pistes
    /// avec `all_tracks`. Un clip à cheval sur `start` est coupé en deux.
    InsertClip {
        track_id: Id,
        #[serde(default)]
        media_id: Option<Id>,
        #[serde(default)]
        source_sequence_id: Option<Id>,
        #[serde(default)]
        generator: Option<Generator>,
        start: Time,
        #[serde(default)]
        source_in: Option<Time>,
        #[serde(default)]
        duration: Option<Time>,
        #[serde(default)]
        audio_track_id: Option<Id>,
        #[serde(default)]
        all_tracks: bool,
    },
    /// Copie le clip (effets, propriétés, vitesse, repères) à `start`, sur sa
    /// piste ou sur `track_id` de la même séquence. Ses clips liés sont copiés
    /// avec lui, au même écart, et les copies sont liées entre elles.
    DuplicateClip {
        clip_id: Id,
        #[serde(default)]
        track_id: Option<Id>,
        start: Time,
    },
    /// Pose une copie de `clip` (tel que le projet l'écrit, par exemple tiré de
    /// get_project) : ses identifiants et sa liaison sont ignorés, tout le
    /// reste est revérifié. Sert à copier d'une séquence à l'autre.
    PasteClip {
        track_id: Id,
        start: Time,
        clip: Box<Clip>,
    },
    /// Pose des sous-titres : une réplique = un clip de texte, calé sur la
    /// grille d'images (deux répliques qui se chevauchent : la première est
    /// raccourcie ; qui commencent sur la même image : réunies). Sur
    /// `track_id` (piste vidéo, libre à ces endroits) ou, sans elle, sur une
    /// nouvelle piste « Sous-titres » de la séquence (la principale par
    /// défaut). `style` : propriétés de texte (`font_size`, `color`,
    /// `outline_width`, `position`…) qui remplacent le style par défaut (blanc
    /// cerné de noir, en bas de l'image). Renvoie [piste, clips…].
    AddSubtitles {
        #[serde(default)]
        sequence_id: Option<Id>,
        #[serde(default)]
        track_id: Option<Id>,
        cues: Vec<crate::subtitles::Cue>,
        #[serde(default)]
        style: BTreeMap<String, Value>,
    },
    /// Supprime le clip et ceux qui lui sont liés.
    RemoveClip {
        clip_id: Id,
    },
    /// Supprime le clip (et ses clips liés) et referme le trou : ce qui suit
    /// sur les mêmes pistes, ou sur toutes avec `all_tracks`, recule d'autant.
    RippleDelete {
        clip_id: Id,
        #[serde(default)]
        all_tracks: bool,
    },
    /// Un document photo : une séquence d'image fixe de `width` × `height`, avec un calque « Fond » de couleur unie
    /// (blanc par défaut). Renvoie [séquence, piste du fond, clip du fond]. Avec `main`, elle devient la séquence
    /// principale (la première).
    AddPhotoDocument {
        #[serde(default)]
        name: Option<String>,
        width: u32,
        height: u32,
        #[serde(default)]
        background: Option<crate::value::Color>,
        #[serde(default)]
        main: bool,
    },
    /// Pose (ou retire, avec `None`) la transcription d'un média : ce qui est dit, en temps du média.
    SetTranscript {
        media_id: Id,
        transcript: Option<crate::transcript::Transcript>,
    },
    /// Retire des plages de temps de la séquence, sur toutes ses pistes non verrouillées, et referme les trous :
    /// ce qui suit recule. Les clips à cheval sont coupés aux bords des plages. Sert à supprimer les silences et
    /// à monter par le texte. Les plages sont alignées sur les images ; celles qui se touchent sont réunies.
    RemoveRanges {
        #[serde(default)]
        sequence_id: Option<Id>,
        ranges: Vec<TimeRange>,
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
    /// Arrêt sur image : à `at` (temps de la séquence, dans le clip), l'image
    /// du clip est tenue pendant `duration` (défaut 2 s) ; ce qui suit sur les
    /// pistes du clip et de ses clips liés (ou toutes avec `all_tracks`)
    /// recule d'autant, le son lié laisse un silence. Le clip est coupé à `at`
    /// et le segment arrêté (une copie du clip, `speed_ramp` à 0) est inséré.
    /// Renvoie [segment arrêté].
    FreezeFrame {
        clip_id: Id,
        at: Time,
        #[serde(default)]
        duration: Option<Time>,
        #[serde(default)]
        all_tracks: bool,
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
    /// Remplace toute l'animation d'une propriété du clip par ces images clés
    /// (au moins une ; `time` relatif au début du clip). Sert à poser une
    /// animation d'un coup et à coller celle d'un autre clip.
    SetClipAnimation {
        clip_id: Id,
        prop: String,
        keys: Vec<Keyframe>,
    },
    /// Ajoute un masque à un clip d'une piste vidéo ; renvoie son identifiant.
    /// `props` : valeurs de départ (voir `MASK_PROPS`), en pixels du calque
    /// depuis son centre.
    AddMask {
        clip_id: Id,
        shape: MaskShape,
        #[serde(default)]
        mode: MaskMode,
        #[serde(default)]
        inverted: bool,
        #[serde(default)]
        props: BTreeMap<String, Value>,
    },
    RemoveMask {
        clip_id: Id,
        mask_id: Id,
    },
    /// Change le mode de combinaison ou l'inversion d'un masque (ce qui est donné).
    SetMask {
        clip_id: Id,
        mask_id: Id,
        #[serde(default)]
        mode: Option<MaskMode>,
        #[serde(default)]
        inverted: Option<bool>,
    },
    /// Fixe une propriété d'un masque ; retire son animation.
    SetMaskProp {
        clip_id: Id,
        mask_id: Id,
        name: String,
        value: Value,
    },
    /// Remplace toute l'animation d'une propriété d'un masque (au moins une
    /// image clé ; `time` relatif au début du clip).
    SetMaskAnimation {
        clip_id: Id,
        mask_id: Id,
        prop: String,
        keys: Vec<Keyframe>,
    },
    /// Lie des clips d'une même séquence (ex. l'image et le son d'une prise) :
    /// déplacer, rogner, couper, supprimer ou changer la vitesse de l'un agit
    /// sur tous. Un clip déjà lié fait entrer tout son groupe.
    LinkClips {
        clip_ids: Vec<Id>,
    },
    /// Détache ces clips de leur groupe ; un groupe réduit à un clip disparaît.
    UnlinkClips {
        clip_ids: Vec<Id>,
    },
    /// Transition sur la coupe entre `clip_id` et le clip qui le suit bord à
    /// bord sur la même piste. Retirée d'office dès que les deux clips ne se
    /// touchent plus.
    AddTransition {
        clip_id: Id,
        kind: String,
        duration: Time,
        #[serde(default)]
        align: CutAlign,
        #[serde(default)]
        params: BTreeMap<String, Value>,
    },
    RemoveTransition {
        transition_id: Id,
    },
    /// Repère sur une séquence (`time` sur la timeline ; sans `sequence_id`, la
    /// principale) ou, avec `clip_id`, sur un clip (`time` relatif à son début).
    AddMarker {
        #[serde(default)]
        sequence_id: Option<Id>,
        #[serde(default)]
        clip_id: Option<Id>,
        time: Time,
        #[serde(default)]
        duration: Time,
        #[serde(default)]
        name: String,
        #[serde(default)]
        note: String,
        #[serde(default)]
        color: MarkerColor,
    },
    RemoveMarker {
        marker_id: Id,
    },
}

impl Command {
    /// Le nom de la commande, celui du champ `type` en JSON (et de l'outil MCP).
    pub fn name(&self) -> &'static str {
        match self {
            Command::ImportMedia { .. } => "import_media",
            Command::RelinkMedia { .. } => "relink_media",
            Command::AddSequence { .. } => "add_sequence",
            Command::RemoveSequence { .. } => "remove_sequence",
            Command::SetSequence { .. } => "set_sequence",
            Command::AddTrack { .. } => "add_track",
            Command::RemoveTrack { .. } => "remove_track",
            Command::SetTrackFlags { .. } => "set_track_flags",
            Command::AddClip { .. } => "add_clip",
            Command::InsertClip { .. } => "insert_clip",
            Command::DuplicateClip { .. } => "duplicate_clip",
            Command::PasteClip { .. } => "paste_clip",
            Command::RemoveClip { .. } => "remove_clip",
            Command::RippleDelete { .. } => "ripple_delete",
            Command::RemoveRanges { .. } => "remove_ranges",
            Command::MoveTrack { .. } => "move_track",
            Command::SetTranscript { .. } => "set_transcript",
            Command::AddPhotoDocument { .. } => "add_photo_document",
            Command::MoveClip { .. } => "move_clip",
            Command::TrimClip { .. } => "trim_clip",
            Command::SplitClip { .. } => "split_clip",
            Command::AddEffect { .. } => "add_effect",
            Command::RemoveEffect { .. } => "remove_effect",
            Command::AddSubtitles { .. } => "add_subtitles",
            Command::SetParam { .. } => "set_param",
            Command::SetKeyframe { .. } => "set_keyframe",
            Command::RemoveKeyframe { .. } => "remove_keyframe",
            Command::SetClipSpeed { .. } => "set_clip_speed",
            Command::FreezeFrame { .. } => "freeze_frame",
            Command::SetClipProp { .. } => "set_clip_prop",
            Command::SetClipKeyframe { .. } => "set_clip_keyframe",
            Command::RemoveClipKeyframe { .. } => "remove_clip_keyframe",
            Command::SetClipAnimation { .. } => "set_clip_animation",
            Command::AddMask { .. } => "add_mask",
            Command::RemoveMask { .. } => "remove_mask",
            Command::SetMask { .. } => "set_mask",
            Command::SetMaskProp { .. } => "set_mask_prop",
            Command::SetMaskAnimation { .. } => "set_mask_animation",
            Command::LinkClips { .. } => "link_clips",
            Command::UnlinkClips { .. } => "unlink_clips",
            Command::AddTransition { .. } => "add_transition",
            Command::RemoveTransition { .. } => "remove_transition",
            Command::AddMarker { .. } => "add_marker",
            Command::RemoveMarker { .. } => "remove_marker",
        }
    }
}

/// Une plage de temps de la séquence, `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: Time,
    pub end: Time,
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
        let (pos, ci) = self.find_clip(id)?;
        if self.track(pos).locked {
            return err(format!("piste {} verrouillée", self.track(pos).id));
        }
        Ok((pos, ci))
    }

    /// (piste, index du clip), même sur une piste verrouillée : pour lire, pas pour modifier.
    fn find_clip(&self, id: Id) -> Res<(Pos, usize)> {
        for (si, seq) in self.sequences.iter().enumerate() {
            for (ti, track) in seq.tracks.iter().enumerate() {
                if let Some(ci) = track.clips.iter().position(|c| c.id == id) {
                    return Ok(((si, ti), ci));
                }
            }
        }
        err(format!("clip {id} introuvable"))
    }

    /// Pose un clip déjà construit, après toutes les vérifications de place et de source.
    fn place(&mut self, dest: Pos, clip: Clip) -> Res<()> {
        let info = self.source_info(clip.source)?;
        self.check_accepts(dest, clip.source)?;
        // Une vidéo passée d'une piste vidéo à une piste audio perdrait
        // le sens de sa position ou de son volume : on demande de les retirer.
        let kind = self.track(dest).kind;
        if let Some(name) = clip.props.keys().find(|n| !PropSpec::find(n).is_some_and(|p| p.applies(kind, clip.source)))
        {
            return err(format!(
                "la propriété `{name}` du clip {} ne va pas sur la piste de destination : remets-la par défaut avant",
                clip.id
            ));
        }
        self.check_range(dest, info.limit, clip.start, clip.source_in, clip.span())?;
        self.check_free(dest, clip.start, clip.duration, None)?;
        self.insert_clip(dest, clip);
        Ok(())
    }

    /// Copie vérifiée d'un clip (venu du projet ou d'un agent) pour la piste
    /// `dest`, à `start` : nouveaux identifiants, aucune liaison, valeurs
    /// contrôlées comme si elles avaient été posées une à une.
    fn adopt_clip(&mut self, dest: Pos, clip: &Clip, start: Time) -> Res<Clip> {
        let (fps, kind) = (self.fps(dest), self.track(dest).kind);
        let info = self.source_info(clip.source)?;
        check_speed(clip.speed)?;
        if !info.timed && clip.speed != Speed::NORMAL {
            return err("une image fixe ou un générateur ne défile pas : sa vitesse doit être 1");
        }
        let mut copy = clip.clone();
        copy.id = self.alloc();
        copy.start = fps.snap(start);
        copy.duration = fps.snap(clip.duration);
        copy.source_in = if info.timed { fps.snap(clip.source_in) } else { Time::ZERO };
        copy.link = None;
        for effect in &mut copy.effects {
            if effect.kind.trim().is_empty() {
                return err("nom d'effet vide");
            }
            effect.id = self.alloc();
            for (name, param) in &mut effect.params {
                *param = checked_param(name, param, fps, |v| v.check())?;
            }
        }
        for (name, param) in &mut copy.props {
            *param = checked_param(name, param, fps, |v| check_prop(name, kind, clip.source, v))?;
        }
        for marker in &mut copy.markers {
            marker.id = self.alloc();
            marker.time = fps.snap(marker.time);
            marker.duration = fps.snap(marker.duration);
            if marker.duration < Time::ZERO {
                return err("la durée d'un repère ne peut pas être négative");
            }
        }
        copy.markers.sort_by_key(|m| m.time);
        Ok(copy)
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

    /// Le masque `mask_id` du clip `clip_id`, la durée du clip et la cadence.
    fn mask_mut(&mut self, clip_id: Id, mask_id: Id) -> Res<(&mut Mask, Time, Fps)> {
        let (pos, ci) = self.locate_clip(clip_id)?;
        let fps = self.fps(pos);
        let clip = &mut self.track_mut(pos).clips[ci];
        let duration = clip.duration;
        let mask = clip
            .masks
            .iter_mut()
            .find(|m| m.id == mask_id)
            .ok_or_else(|| EditError(format!("masque {mask_id} introuvable sur le clip {clip_id}")))?;
        Ok((mask, duration, fps))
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

    /// Le clip et ceux qui lui sont liés, lui en premier.
    fn group(&self, id: Id) -> Res<Vec<Id>> {
        let clip = self.clip(id).ok_or_else(|| EditError(format!("clip {id} introuvable")))?;
        let mut ids = vec![id];
        if let Some(link) = clip.link {
            ids.extend(self.clips().filter(|c| c.link == Some(link) && c.id != id).map(|c| c.id));
        }
        Ok(ids)
    }

    fn set_link(&mut self, ids: &[Id], link: Option<Id>) {
        for clip in self.sequences.iter_mut().flat_map(|s| &mut s.tracks).flat_map(|t| &mut t.clips) {
            if ids.contains(&clip.id) {
                clip.link = link;
            }
        }
    }

    /// Un groupe réduit à un seul clip (les autres supprimés, détachés, ou
    /// partis avec leur piste) n'a plus de sens : on le dissout.
    fn tidy_links(&mut self) {
        let mut count = BTreeMap::<Id, usize>::new();
        for link in self.clips().filter_map(|c| c.link) {
            *count.entry(link).or_default() += 1;
        }
        if count.values().all(|&n| n > 1) {
            return;
        }
        for clip in self.sequences.iter_mut().flat_map(|s| &mut s.tracks).flat_map(|t| &mut t.clips) {
            if clip.link.is_some_and(|link| count[&link] < 2) {
                clip.link = None;
            }
        }
    }

    /// Source, début, point d'entrée et durée d'un nouveau clip, valeurs par
    /// défaut comprises et alignés sur la grille.
    fn resolve_new_clip(
        &self,
        pos: Pos,
        (media_id, sequence_id, generator): (Option<Id>, Option<Id>, Option<Generator>),
        start: Time,
        source_in: Option<Time>,
        duration: Option<Time>,
    ) -> Res<(Source, Time, Time, Time)> {
        let source = match (media_id, sequence_id, generator) {
            (Some(id), None, None) => Source::Media(id),
            (None, Some(id), None) => Source::Sequence(id),
            (None, None, Some(generator)) => Source::Generator(generator),
            _ => return err("indiquer une source, et une seule : `media_id`, `source_sequence_id` ou `generator`"),
        };
        let fps = self.fps(pos);
        let info = self.source_info(source)?;
        self.check_accepts(pos, source)?;
        let source_in = if info.timed { fps.snap(source_in.unwrap_or(Time::ZERO)) } else { Time::ZERO };
        let duration = match (duration, info.length) {
            (Some(d), _) => fps.snap(d),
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
        Ok((source, fps.snap(start), source_in, duration))
    }

    /// Pistes touchées par un montage en décalage : celles données ou, avec
    /// `all_tracks`, toutes les pistes non verrouillées de la séquence.
    fn ripple_tracks(&self, si: usize, mut tracks: Vec<Pos>, all_tracks: bool) -> Vec<Pos> {
        if all_tracks {
            let seq = &self.sequences[si];
            tracks = (0..seq.tracks.len()).filter(|&ti| !seq.tracks[ti].locked).map(|ti| (si, ti)).collect();
        }
        tracks.sort();
        tracks.dedup();
        tracks
    }

    /// Décale de `by` (positif : vers la droite) tous les clips de ces pistes
    /// qui commencent à `from` ou après, et les repères de la séquence si
    /// `markers`. Pour refermer (`by` négatif), l'espace `[from + by, from)`
    /// doit être libre. Un clip lié ne peut pas partir sans les siens.
    fn shift_after(&mut self, si: usize, tracks: &[Pos], from: Time, by: Time, markers: bool) -> Res<()> {
        let mut moved = Vec::new();
        for &pos in tracks {
            for c in &self.track(pos).clips {
                if by < Time::ZERO && c.start < from && from + by < c.end() {
                    return err(format!(
                        "le clip {} (piste {}) occupe l'espace à refermer : rien ne peut glisser à sa place",
                        c.id,
                        self.track(pos).id
                    ));
                }
                if c.start >= from {
                    moved.push(c.id);
                }
            }
        }
        for &id in &moved {
            if let Some(partner) = self.group(id)?.into_iter().find(|m| !moved.contains(m)) {
                return err(format!(
                    "le clip {id} bougerait sans le clip {partner} auquel il est lié : ajoute `all_tracks`, ou \
                     détache-les avec `unlink_clips`"
                ));
            }
        }
        for &pos in tracks {
            for c in self.track_mut(pos).clips.iter_mut().filter(|c| c.start >= from) {
                c.start = c.start + by;
            }
        }
        if markers {
            for m in self.sequences[si].markers.iter_mut().filter(|m| m.time >= from) {
                m.time = m.time + by;
            }
        }
        Ok(())
    }

    /// Regroupe les moitiés droites issues d'un même groupe ; celles restées
    /// seules ne sont plus liées.
    fn relink_halves(&mut self, rights: &[Id]) {
        let mut by_group: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for &id in rights {
            if let Some(link) = self.clip(id).and_then(|c| c.link) {
                by_group.entry(link).or_default().push(id);
            }
        }
        for ids in by_group.into_values() {
            let link = if ids.len() > 1 { Some(self.alloc()) } else { None };
            self.set_link(&ids, link);
        }
    }

    /// Rogne un clip : ses bords bougent de `ds` (gauche) et `de` (droit).
    fn trim_one(&mut self, id: Id, ds: Option<Time>, de: Option<Time>) -> Res<()> {
        let (pos, ci) = self.locate_clip(id)?;
        let old = self.track(pos).clips[ci].clone();
        let delta = ds.unwrap_or(Time::ZERO);
        let new_start = old.start + delta;
        let new_end = old.end() + de.unwrap_or(Time::ZERO);
        let info = self.source_info(old.source)?;
        let duration = new_end - new_start;
        let speed = old.speed;
        // Image fixe ou générateur : rien ne défile, le point d'entrée ne bouge pas.
        // À l'envers, c'est le bord droit qui correspond au début de la plage de source.
        let source_in = if !info.timed {
            old.source_in
        } else if speed.is_reversed() {
            old.source_in + old.span() - old.travel(new_end - old.start)
        } else {
            old.source_in + old.travel(delta)
        };
        if duration <= Time::ZERO {
            return err(format!("la durée du clip {id} doit rester positive"));
        }
        // La source parcourue par le clip rogné, mesurée sur la rampe d'avant (les clés reculent ensuite d'autant).
        // Un arrêt sur image (rampe à 0) ne parcourt rien : au moins un tick, pour vérifier le point d'entrée.
        let span = (old.travel(delta + duration) - old.travel(delta)).max(Time(1));
        self.check_range(pos, info.limit, new_start, source_in, span)?;
        self.check_free(pos, new_start, duration, Some(old.id))?;
        let clip = &mut self.track_mut(pos).clips[ci];
        clip.start = new_start;
        clip.duration = duration;
        clip.source_in = source_in;
        // Les animations restent accrochées au contenu, pas au bord du clip.
        shift_keyframes(clip, delta);
        Ok(())
    }

    /// Coupe un clip à `at` (déjà sur la grille) ; renvoie l'identifiant de la moitié droite.
    fn split_one(&mut self, id: Id, at: Time) -> Res<Id> {
        let (pos, ci) = self.locate_clip(id)?;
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
            (source_in + right.span() - right.travel(offset), source_in)
        } else {
            (source_in, source_in + right.travel(offset))
        };
        right.id = self.alloc();
        right.start = at;
        right.duration = end - at;
        right.source_in = right_in;
        for effect in &mut right.effects {
            effect.id = self.alloc();
        }
        // Chaque repère reste dans la moitié où il tombe.
        right.markers.retain(|m| m.time >= offset);
        for marker in &mut right.markers {
            marker.id = self.alloc();
        }
        shift_keyframes(&mut right, offset);
        let new_id = right.id;
        let track = self.track_mut(pos);
        track.clips[ci].duration = offset;
        track.clips[ci].source_in = left_in;
        track.clips[ci].markers.retain(|m| m.time < offset);
        track.clips.insert(ci + 1, right);
        // La transition de la fin du clip passe à sa moitié droite.
        for t in track.transitions.iter_mut().filter(|t| t.left == id) {
            t.left = new_id;
        }
        Ok(new_id)
    }

    /// Après un changement de la propriété `prop` : si c'est la rampe de
    /// vitesse, la source doit défiler et couvrir toute la plage parcourue.
    fn check_ramp(&self, clip_id: Id, prop: &str) -> Res<()> {
        if prop != "speed_ramp" {
            return Ok(());
        }
        let (pos, ci) = self.locate_clip(clip_id)?;
        let clip = &self.track(pos).clips[ci];
        let info = self.source_info(clip.source)?;
        if !info.timed {
            return err(format!("le clip {clip_id} est une image fixe : il ne défile pas, pas de rampe de vitesse"));
        }
        // Rampe à 0 : rien de parcouru, mais le point d'entrée doit rester dans le média.
        self.check_range(pos, info.limit, clip.start, clip.source_in, clip.span().max(Time(1)))
            .map_err(|e| EditError(format!("avec cette rampe de vitesse, {e}")))
    }

    fn speed_one(&mut self, id: Id, speed: Speed, keep_duration: bool) -> Res<()> {
        let (pos, ci) = self.locate_clip(id)?;
        let fps = self.fps(pos);
        let mut clip = self.track(pos).clips[ci].clone();
        let info = self.source_info(clip.source)?;
        if !info.timed {
            return err(format!(
                "le clip {id} est une image fixe ou un générateur : il ne défile pas, pas de vitesse à régler"
            ));
        }
        if !keep_duration {
            // Même contenu, autre durée.
            let span = clip.span();
            clip.speed = speed;
            clip.duration =
                if clip.has_ramp() { duration_covering(&clip, span, fps)? } else { fps.snap(speed.duration_for(span)) };
            if clip.duration <= Time::ZERO {
                return err("le clip deviendrait plus court qu'une image");
            }
        }
        clip.speed = speed;
        self.check_range(pos, info.limit, clip.start, clip.source_in, clip.span().max(Time(1)))?;
        self.check_free(pos, clip.start, clip.duration, Some(clip.id))?;
        self.track_mut(pos).clips[ci] = clip;
        Ok(())
    }

    /// Applique une commande et renvoie les identifiants créés.
    /// Peut laisser le projet à moitié modifié en cas d'erreur : c'est
    /// `Editor` qui garantit l'atomicité en travaillant sur une copie.
    pub(crate) fn apply(&mut self, cmd: &Command) -> Res<Vec<Id>> {
        let ids = self.apply_one(cmd)?;
        self.tidy_links();
        self.tidy_transitions()?;
        Ok(ids)
    }

    /// Retire les transitions dont les clips ne se touchent plus, puis vérifie
    /// les autres : une commande qui en rendrait une impossible est refusée.
    fn tidy_transitions(&mut self) -> Res<()> {
        for si in 0..self.sequences.len() {
            for ti in 0..self.sequences[si].tracks.len() {
                let Track { clips, transitions, .. } = &mut self.sequences[si].tracks[ti];
                if transitions.is_empty() {
                    continue;
                }
                transitions.retain(|t| {
                    let i = clips.iter().position(|c| c.id == t.left);
                    i.is_some_and(|i| clips.get(i + 1).is_some_and(|r| r.id == t.right && r.start == clips[i].end()))
                });
                self.check_transitions((si, ti))?;
            }
        }
        Ok(())
    }

    fn check_transitions(&self, pos: Pos) -> Res<()> {
        let track = self.track(pos);
        let clip = |id: Id| track.clips.iter().find(|c| c.id == id);
        for t in &track.transitions {
            let (Some(left), Some(right)) = (clip(t.left), clip(t.right)) else { continue };
            // Chaque clip doit contenir la part de ses transitions, à ses deux bords.
            for c in [left, right] {
                let used = track.transitions.iter().fold(Time::ZERO, |sum, o| {
                    sum + if o.left == c.id {
                        o.before()
                    } else if o.right == c.id {
                        o.after()
                    } else {
                        Time::ZERO
                    }
                });
                if used > c.duration {
                    return err(format!(
                        "le clip {} ({:.3}s) est trop court pour la transition {} ({:.3}s) : raccourcis-la",
                        c.id,
                        c.duration.as_secs(),
                        t.id,
                        t.duration.as_secs()
                    ));
                }
            }
            if !self.has_handles(pos, left, Time::ZERO, t.after())? {
                return err(format!(
                    "la source du clip {} n'a pas assez de contenu après sa fin pour la transition {} : \
                     raccourcis-la, ou place-la avant la coupe (`align` = \"end_at_cut\")",
                    left.id, t.id
                ));
            }
            if !self.has_handles(pos, right, t.before(), Time::ZERO)? {
                return err(format!(
                    "la source du clip {} n'a pas assez de contenu avant son début pour la transition {} : \
                     raccourcis-la, ou place-la après la coupe (`align` = \"start_at_cut\")",
                    right.id, t.id
                ));
            }
        }
        Ok(())
    }

    /// La source du clip a-t-elle du contenu `before` avant son début et
    /// `after` après sa fin (en temps de timeline) ?
    fn has_handles(&self, pos: Pos, clip: &Clip, before: Time, after: Time) -> Res<bool> {
        let info = self.source_info(clip.source)?;
        if !info.timed {
            return Ok(true);
        }
        let s = clip.speed;
        // Source demandée avant `source_in` et après la fin de la plage ; à l'envers,
        // le début du clip correspond à la fin de la plage.
        let (pre, post) =
            if s.is_reversed() { (s.scale(after), s.scale(before)) } else { (s.scale(before), s.scale(after)) };
        let past_end = |total: Time| clip.source_in + clip.span() + post > total + self.fps(pos).frame();
        Ok(clip.source_in - pre >= Time::ZERO && !info.limit.is_some_and(past_end))
    }

    fn apply_one(&mut self, cmd: &Command) -> Res<Vec<Id>> {
        match cmd {
            Command::ImportMedia { path, kind, duration, width, height, fps, has_audio } => {
                let id = self.alloc();
                let media = Media {
                    id,
                    path: path.clone(),
                    kind: *kind,
                    duration: *duration,
                    width: *width,
                    height: *height,
                    fps: *fps,
                    has_audio: *has_audio,
                    transcript: None,
                };
                self.media.push(checked_media(media)?);
                Ok(vec![id])
            }

            Command::RelinkMedia { media_id, path, duration, width, height, fps, has_audio } => {
                let mi = self.media.iter().position(|m| m.id == *media_id);
                let mi = mi.ok_or_else(|| EditError(format!("média {media_id} introuvable")))?;
                let old = &self.media[mi];
                // Ce qui n'est pas redonné reste tel quel ; les dimensions vont ensemble.
                let (width, height) =
                    if width.is_some() || height.is_some() { (*width, *height) } else { (old.width, old.height) };
                let media = Media {
                    id: old.id,
                    path: path.clone(),
                    kind: old.kind,
                    duration: duration.or(old.duration),
                    width,
                    height,
                    fps: fps.or(old.fps),
                    has_audio: has_audio.or(old.has_audio),
                    // Le même enregistrement, ailleurs : ce qui y est dit ne change pas.
                    transcript: old.transcript.clone(),
                };
                self.media[mi] = checked_media(media)?;
                // Chaque clip qui s'en sert doit encore tenir dans le fichier, et
                // garder du son s'il est sur une piste audio.
                for si in 0..self.sequences.len() {
                    for ti in 0..self.sequences[si].tracks.len() {
                        let pos = (si, ti);
                        for c in self.track(pos).clips.iter().filter(|c| c.source == Source::Media(*media_id)) {
                            let limit = self.media[mi].duration;
                            self.check_accepts(pos, c.source)
                                .and_then(|_| self.check_range(pos, limit, c.start, c.source_in, c.span()))
                                .map_err(|e| {
                                    EditError(format!("le nouveau fichier ne convient pas au clip {} : {e}", c.id))
                                })?;
                        }
                    }
                }
                Ok(vec![])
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
                self.sequences.push(Sequence {
                    id,
                    name,
                    settings,
                    tracks: Vec::new(),
                    markers: Vec::new(),
                    still: false,
                });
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
                tracks.push(Track {
                    id,
                    name,
                    kind: *kind,
                    muted: false,
                    locked: false,
                    clips: Vec::new(),
                    transitions: Vec::new(),
                });
                Ok(vec![id])
            }

            Command::MoveTrack { track_id, index } => {
                let (si, ti) = self.unlocked_track(*track_id)?;
                let n = self.sequences[si].tracks.len();
                if *index >= n {
                    return err(format!("place {index} impossible : la séquence a {n} pistes (de 0 à {})", n - 1));
                }
                let track = self.sequences[si].tracks.remove(ti);
                self.sequences[si].tracks.insert(*index, track);
                Ok(vec![])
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

            Command::AddClip {
                track_id,
                media_id,
                source_sequence_id,
                generator,
                start,
                source_in,
                duration,
                audio_track_id,
            } => {
                let pos = self.unlocked_track(*track_id)?;
                // Dans une image fixe, un calque commence à 0 et dure une image.
                let (start, duration) = if self.sequences[pos.0].still {
                    (&Time::ZERO, &Some(self.sequences[pos.0].settings.fps.frames_to_time(1)))
                } else {
                    (start, duration)
                };
                let (source, start, source_in, duration) = self.resolve_new_clip(
                    pos,
                    (*media_id, *source_sequence_id, *generator),
                    *start,
                    *source_in,
                    *duration,
                )?;
                let info = self.source_info(source)?;
                if let Some(audio) = audio_track_id {
                    let apos = self.unlocked_track(*audio)?;
                    if self.track(pos).kind != TrackKind::Video {
                        return err(format!(
                            "`audio_track_id` pose le son d'une vidéo à côté de son image : la piste {track_id} \
                             n'est pas une piste vidéo"
                        ));
                    }
                    if self.track(apos).kind != TrackKind::Audio {
                        return err(format!("la piste {audio} n'est pas une piste audio"));
                    }
                    if apos.0 != pos.0 {
                        return err("la piste audio doit être dans la même séquence que la piste vidéo");
                    }
                    if matches!(source, Source::Generator(_)) {
                        return err("un générateur n'a pas de son : retire `audio_track_id`");
                    }
                }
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
                        link: None,
                        markers: Vec::new(),
                        masks: Vec::new(),
                    },
                );
                let Some(audio) = audio_track_id else { return Ok(vec![id]) };
                // Le son : même source, même plage, au même endroit.
                let sound = self.apply_one(&Command::AddClip {
                    track_id: *audio,
                    media_id: *media_id,
                    source_sequence_id: *source_sequence_id,
                    generator: None,
                    start,
                    source_in: Some(source_in),
                    duration: Some(duration),
                    audio_track_id: None,
                })?[0];
                let link = self.alloc();
                self.set_link(&[id, sound], Some(link));
                Ok(vec![id, sound])
            }

            Command::InsertClip {
                track_id,
                media_id,
                source_sequence_id,
                generator,
                start,
                source_in,
                duration,
                audio_track_id,
                all_tracks,
            } => {
                let pos = self.unlocked_track(*track_id)?;
                let (_, start, source_in, duration) = self.resolve_new_clip(
                    pos,
                    (*media_id, *source_sequence_id, *generator),
                    *start,
                    *source_in,
                    *duration,
                )?;
                let mut tracks = vec![pos];
                if let Some(audio) = audio_track_id {
                    tracks.push(self.unlocked_track(*audio)?);
                }
                let tracks = self.ripple_tracks(pos.0, tracks, *all_tracks);
                // Ce qui est à cheval sur le point d'insertion est coupé, puis tout ce qui suit glisse.
                let mut rights = Vec::new();
                for &p in &tracks {
                    if let Some(c) = self.track(p).clips.iter().find(|c| c.start < start && start < c.end()) {
                        rights.push(self.split_one(c.id, start)?);
                    }
                }
                self.relink_halves(&rights);
                self.shift_after(pos.0, &tracks, start, duration, *all_tracks)?;
                self.apply_one(&Command::AddClip {
                    track_id: *track_id,
                    media_id: *media_id,
                    source_sequence_id: *source_sequence_id,
                    generator: *generator,
                    start,
                    source_in: Some(source_in),
                    duration: Some(duration),
                    audio_track_id: *audio_track_id,
                })
            }

            Command::RemoveClip { clip_id } => {
                for id in self.group(*clip_id)? {
                    let (pos, ci) = self.locate_clip(id)?;
                    self.track_mut(pos).clips.remove(ci);
                }
                Ok(vec![])
            }

            Command::RippleDelete { clip_id, all_tracks } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let (end, duration) = (self.track(pos).clips[ci].end(), self.track(pos).clips[ci].duration);
                let mut tracks = Vec::new();
                for id in self.group(*clip_id)? {
                    let (p, ci) = self.locate_clip(id)?;
                    self.track_mut(p).clips.remove(ci);
                    tracks.push(p);
                }
                let tracks = self.ripple_tracks(pos.0, tracks, *all_tracks);
                self.shift_after(pos.0, &tracks, end, Time::ZERO - duration, *all_tracks)?;
                Ok(vec![])
            }

            Command::AddPhotoDocument { name, width, height, background, main } => {
                if !(1..=16_384).contains(width) || !(1..=16_384).contains(height) {
                    return err(format!("taille {width} × {height} impossible : de 1 à 16 384 pixels de côté"));
                }
                let id = self.alloc();
                let fps = self.sequences[0].settings.fps;
                let settings = Settings { width: *width, height: *height, fps, sample_rate: 48_000 };
                let n = self.sequences.iter().filter(|s| s.still).count() + 1;
                let name = name.clone().unwrap_or_else(|| format!("Image {n}"));
                let seq = Sequence { id, name, settings, tracks: Vec::new(), markers: Vec::new(), still: true };
                if *main {
                    self.sequences.insert(0, seq);
                } else {
                    self.sequences.push(seq);
                }
                let track = self.apply_one(&Command::AddTrack {
                    sequence_id: Some(id),
                    kind: TrackKind::Video,
                    name: Some("Fond".into()),
                })?[0];
                let clip = self.apply_one(&Command::AddClip {
                    track_id: track,
                    media_id: None,
                    source_sequence_id: None,
                    generator: Some(Generator::Solid),
                    start: Time::ZERO,
                    source_in: None,
                    duration: None,
                    audio_track_id: None,
                })?[0];
                let color = background.unwrap_or(crate::value::Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
                self.apply_one(&Command::SetClipProp {
                    clip_id: clip,
                    name: "color".into(),
                    value: Value::Color(color),
                })?;
                Ok(vec![id, track, clip])
            }

            Command::SetTranscript { media_id, transcript } => {
                if let Some(t) = transcript {
                    t.check().map_err(EditError)?;
                }
                let media = self
                    .media
                    .iter_mut()
                    .find(|m| m.id == *media_id)
                    .ok_or_else(|| EditError(format!("média {media_id} introuvable")))?;
                if transcript.is_some() && media.has_audio == Some(false) {
                    return err(format!("le média {media_id} n'a pas de son : rien à transcrire"));
                }
                media.transcript = transcript.clone();
                Ok(vec![])
            }

            Command::RemoveRanges { sequence_id, ranges } => {
                let si = self.seq_index(*sequence_id)?;
                let fps = self.sequences[si].settings.fps;
                let mut spans: Vec<(Time, Time)> = Vec::new();
                for r in ranges {
                    if r.start < Time::ZERO || r.end <= r.start {
                        return err(format!(
                            "plage invalide : {:.3}s à {:.3}s (il faut 0 ≤ début < fin)",
                            r.start.as_secs(),
                            r.end.as_secs()
                        ));
                    }
                    let (a, b) = (fps.snap(r.start), fps.snap(r.end));
                    if a < b {
                        spans.push((a, b));
                    }
                }
                spans.sort();
                let mut merged: Vec<(Time, Time)> = Vec::new();
                for (a, b) in spans {
                    match merged.last_mut() {
                        Some(last) if a <= last.1 => last.1 = last.1.max(b),
                        _ => merged.push((a, b)),
                    }
                }
                let Some(&(first, _)) = merged.first() else {
                    return err("aucune plage d'au moins une image à retirer");
                };
                let seq = &self.sequences[si];
                if let Some(t) = seq.tracks.iter().find(|t| t.locked && t.clips.iter().any(|c| c.end() > first)) {
                    return err(format!(
                        "la piste {} est verrouillée et a des clips après {:.3}s : elle se désynchroniserait. \
                         Déverrouille-la d'abord.",
                        t.id,
                        first.as_secs()
                    ));
                }
                let tracks = self.ripple_tracks(si, Vec::new(), true);
                // De la dernière plage à la première : les plages restantes ne bougent pas.
                for &(a, b) in merged.iter().rev() {
                    let mut rights = Vec::new();
                    for at in [a, b] {
                        let crossing: Vec<Id> = tracks
                            .iter()
                            .flat_map(|&p| self.track(p).clips.iter())
                            .filter(|c| c.start < at && at < c.end())
                            .map(|c| c.id)
                            .collect();
                        for id in crossing {
                            rights.push(self.split_one(id, at)?);
                        }
                    }
                    self.relink_halves(&rights);
                    for &p in &tracks {
                        self.track_mut(p).clips.retain(|c| !(c.start >= a && c.end() <= b));
                    }
                    for m in self.sequences[si].markers.iter_mut().filter(|m| m.time > a && m.time < b) {
                        m.time = a;
                    }
                    self.shift_after(si, &tracks, b, a - b, true)?;
                }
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
                // Les clips liés suivent du même décalage, chacun sur sa piste.
                let delta = fps.snap(*start) - self.track(pos).clips[ci].start;
                // Tout le groupe est retiré avant d'être reposé : ses clips
                // peuvent se suivre sur une même piste.
                let mut moving = Vec::new();
                for id in self.group(*clip_id)? {
                    let (p, ci) = self.locate_clip(id)?;
                    let dest = if id == *clip_id { target } else { p };
                    moving.push((dest, self.track_mut(p).clips.remove(ci)));
                }
                for (dest, mut clip) in moving {
                    clip.start = fps.snap(clip.start + delta);
                    if clip.start < Time::ZERO && clip.id != *clip_id {
                        return err(format!("le clip lié {} passerait avant 0", clip.id));
                    }
                    self.place(dest, clip)?;
                }
                Ok(vec![])
            }

            Command::DuplicateClip { clip_id, track_id, start } => {
                let (pos, ci) = self.find_clip(*clip_id)?;
                let target = match track_id {
                    Some(id) => self.unlocked_track(*id)?,
                    None => pos,
                };
                if target.0 != pos.0 {
                    return err(
                        "la piste de destination est dans une autre séquence : utilise `paste_clip` avec le clip \
                         tel que le donne get_project",
                    );
                }
                let delta = self.fps(pos).snap(*start) - self.track(pos).clips[ci].start;
                // Tout le groupe est copié, chaque copie à son écart du clip désigné.
                let group = self.group(*clip_id)?;
                let link = if group.len() > 1 { Some(self.alloc()) } else { None };
                let mut ids = Vec::new();
                for id in group {
                    let (p, ci) = self.find_clip(id)?;
                    let original = self.track(p).clips[ci].clone();
                    let dest = if id == *clip_id { target } else { p };
                    if self.track(dest).locked {
                        return err(format!("piste {} verrouillée", self.track(dest).id));
                    }
                    let mut copy = self.adopt_clip(dest, &original, original.start + delta)?;
                    if copy.start < Time::ZERO {
                        return err(format!("la copie du clip lié {id} passerait avant 0"));
                    }
                    copy.link = link;
                    ids.push(copy.id);
                    self.place(dest, copy)?;
                }
                Ok(ids)
            }

            Command::PasteClip { track_id, start, clip } => {
                let pos = self.unlocked_track(*track_id)?;
                let copy = self.adopt_clip(pos, clip, *start)?;
                let id = copy.id;
                self.place(pos, copy)?;
                Ok(vec![id])
            }

            Command::TrimClip { clip_id, start, end } => {
                if start.is_none() && end.is_none() {
                    return err("indiquer `start` et/ou `end`");
                }
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let fps = self.fps(pos);
                let old = &self.track(pos).clips[ci];
                // Le même déplacement de bord pour tout le groupe : un décalage
                // voulu entre l'image et le son (montage en J ou en L) est gardé.
                let ds = start.map(|t| fps.snap(t) - old.start);
                let de = end.map(|t| fps.snap(t) - old.end());
                for id in self.group(*clip_id)? {
                    self.trim_one(id, ds, de)?;
                }
                Ok(vec![])
            }

            Command::SplitClip { clip_id, at } => {
                let (pos, _) = self.locate_clip(*clip_id)?;
                let at = self.fps(pos).snap(*at);
                let mut rights = Vec::new();
                for id in self.group(*clip_id)? {
                    // Un clip lié que la coupe ne traverse pas reste entier.
                    let crosses = self.clip(id).is_some_and(|c| c.start < at && at < c.end());
                    if id == *clip_id || crosses {
                        rights.push(self.split_one(id, at)?);
                    }
                }
                // Les moitiés gauches gardent le groupe ; les droites en forment un nouveau.
                self.relink_halves(&rights);
                Ok(rights)
            }

            Command::AddSubtitles { sequence_id, track_id, cues, style } => {
                if cues.is_empty() {
                    return err("aucune réplique à poser");
                }
                let (track, si) = match track_id {
                    Some(id) => {
                        let pos = self.unlocked_track(*id)?;
                        if self.track(pos).kind != TrackKind::Video {
                            return err(format!(
                                "la piste {id} n'est pas une piste vidéo : un texte va sur une piste vidéo"
                            ));
                        }
                        if sequence_id.is_some_and(|s| s != self.sequences[pos.0].id) {
                            return err(format!("la piste {id} n'est pas dans la séquence demandée"));
                        }
                        (*id, pos.0)
                    }
                    None => {
                        let si = self.seq_index(*sequence_id)?;
                        let seq = Some(self.sequences[si].id);
                        let add = Command::AddTrack {
                            sequence_id: seq,
                            kind: TrackKind::Video,
                            name: Some("Sous-titres".into()),
                        };
                        (self.apply_one(&add)?[0], si)
                    }
                };
                let settings = self.sequences[si].settings.clone();
                let (fps, h) = (settings.fps, settings.height as f64);
                // Style par défaut : 5 % de la hauteur, en bas, blanc cerné de noir.
                let size = (h * 0.05).round().max(8.0);
                let mut props: BTreeMap<String, Value> = BTreeMap::from([
                    ("font_size".to_string(), Value::Number(size)),
                    ("position".to_string(), Value::Point(Point { x: 0.0, y: (h / 2.0 - h * 0.1).round() })),
                    ("outline_width".to_string(), Value::Number((size * 0.08).round().max(1.0))),
                    ("outline_color".to_string(), Value::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 })),
                ]);
                props.extend(style.iter().map(|(k, v)| (k.clone(), v.clone())));
                if props.contains_key("text") {
                    return err("`style` ne donne pas le texte : il vient de chaque réplique");
                }
                // Calées sur les images, réunies ou raccourcies si elles se gênent.
                let frame = fps.frames_to_time(1);
                let mut sorted = cues.clone();
                sorted.sort_by_key(|c| c.start);
                let mut placed: Vec<(Time, Time, String)> = Vec::new();
                for cue in sorted {
                    if cue.start < Time::ZERO || cue.end <= cue.start {
                        return err(format!("réplique « {} » : la fin doit suivre le début, à partir de 0", cue.text));
                    }
                    if cue.text.trim().is_empty() {
                        continue;
                    }
                    let start = fps.snap(cue.start);
                    let end = fps.snap(cue.end).max(start + frame);
                    if let Some(last) = placed.last_mut() {
                        if last.0 == start {
                            last.1 = last.1.max(end);
                            last.2 = format!("{}\n{}", last.2, cue.text);
                            continue;
                        }
                        last.1 = last.1.min(start);
                    }
                    placed.push((start, end, cue.text));
                }
                let mut ids = vec![track];
                for (start, end, text) in placed {
                    let add = Command::AddClip {
                        track_id: track,
                        media_id: None,
                        source_sequence_id: None,
                        generator: Some(Generator::Text),
                        start,
                        source_in: None,
                        duration: Some(end - start),
                        audio_track_id: None,
                    };
                    let id = self.apply_one(&add)?[0];
                    for (name, value) in props.iter().chain([(&"text".to_string(), &Value::Text(text))]) {
                        self.apply_one(&Command::SetClipProp {
                            clip_id: id,
                            name: name.clone(),
                            value: value.clone(),
                        })?;
                    }
                    ids.push(id);
                }
                Ok(ids)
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
                check_speed(*speed)?;
                for id in self.group(*clip_id)? {
                    self.speed_one(id, *speed, *keep_duration)?;
                }
                Ok(vec![])
            }

            Command::FreezeFrame { clip_id, at, duration, all_tracks } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let fps = self.fps(pos);
                let clip = &self.track(pos).clips[ci];
                if self.track(pos).kind != TrackKind::Video {
                    return err("un arrêt sur image va sur un clip d'une piste vidéo");
                }
                if !self.source_info(clip.source)?.timed {
                    return err(format!(
                        "le clip {clip_id} est une image fixe ou un générateur : il est déjà immobile, rien à arrêter"
                    ));
                }
                let at = fps.snap(*at);
                if at < clip.start || at >= clip.end() {
                    return err(format!(
                        "l'arrêt doit tomber dans le clip, de {:.3}s à {:.3}s (exclu)",
                        clip.start.as_secs(),
                        clip.end().as_secs()
                    ));
                }
                let hold = fps.snap(duration.unwrap_or(Time::from_secs(2.0)));
                if hold <= Time::ZERO {
                    return err("la durée de l'arrêt doit faire au moins une image");
                }
                let mut tracks = Vec::new();
                for id in self.group(*clip_id)? {
                    tracks.push(self.locate_clip(id)?.0);
                }
                let tracks = self.ripple_tracks(pos.0, tracks, *all_tracks);
                // Comme une insertion : ce qui est à cheval sur `at` est coupé, puis tout ce qui suit recule.
                let mut rights = Vec::new();
                for &p in &tracks {
                    if let Some(c) = self.track(p).clips.iter().find(|c| c.start < at && at < c.end()) {
                        rights.push(self.split_one(c.id, at)?);
                    }
                }
                self.relink_halves(&rights);
                // La partie qui commence à `at` sur la piste du clip : c'est elle qu'on arrête.
                let ci = self.track(pos).clips.iter().position(|c| c.start == at).expect("coupé à `at`");
                let after = self.track(pos).clips[ci].clone();
                self.shift_after(pos.0, &tracks, at, hold, *all_tracks)?;
                let mut frozen = after.clone();
                frozen.id = self.alloc();
                frozen.start = at;
                frozen.duration = hold;
                frozen.link = None;
                frozen.markers.clear();
                for effect in &mut frozen.effects {
                    effect.id = self.alloc();
                }
                // L'image montrée tout du long : celle du début de la suite (à l'envers, la fin de sa plage).
                if after.speed.is_reversed() {
                    frozen.source_in = after.source_in + after.span();
                }
                frozen.props.insert("speed_ramp".into(), Param::Static(Value::Number(0.0)));
                let id = frozen.id;
                self.check_free(pos, at, hold, None)?;
                let track = self.track_mut(pos);
                let index = track.clips.partition_point(|c| c.start < at);
                track.clips.insert(index, frozen);
                // Une transition qui entrait dans la suite entre maintenant dans l'arrêt.
                for t in track.transitions.iter_mut().filter(|t| t.right == after.id) {
                    t.right = id;
                }
                Ok(vec![id])
            }

            Command::LinkClips { clip_ids } => {
                let mut members = Vec::new();
                let mut seq = None;
                for id in clip_ids {
                    let ((si, _), _) = self.locate_clip(*id)?;
                    if *seq.get_or_insert(si) != si {
                        return err("on ne lie que des clips d'une même séquence");
                    }
                    for m in self.group(*id)? {
                        if !members.contains(&m) {
                            self.locate_clip(m)?;
                            members.push(m);
                        }
                    }
                }
                if members.len() < 2 {
                    return err("indiquer au moins deux clips à lier");
                }
                let link = self.alloc();
                self.set_link(&members, Some(link));
                Ok(vec![])
            }

            Command::UnlinkClips { clip_ids } => {
                if clip_ids.is_empty() {
                    return err("indiquer au moins un clip à détacher");
                }
                for id in clip_ids {
                    let (pos, ci) = self.locate_clip(*id)?;
                    if self.track_mut(pos).clips[ci].link.take().is_none() {
                        return err(format!("le clip {id} n'est lié à aucun autre"));
                    }
                }
                Ok(vec![])
            }

            Command::AddTransition { clip_id, kind, duration, align, params } => {
                if kind.trim().is_empty() {
                    return err("nom de transition vide");
                }
                for value in params.values() {
                    value.check().map_err(EditError)?;
                }
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let duration = self.fps(pos).snap(*duration);
                if duration <= Time::ZERO {
                    return err("une transition dure au moins une image");
                }
                let track = self.track(pos);
                let end = track.clips[ci].end();
                let Some(right) = track.clips.get(ci + 1).filter(|c| c.start == end).map(|c| c.id) else {
                    return err(format!(
                        "aucun clip ne suit le clip {clip_id} bord à bord : une transition se pose sur la coupe \
                         entre deux clips qui se touchent"
                    ));
                };
                if let Some(t) = track.transitions.iter().find(|t| t.left == *clip_id) {
                    return err(format!(
                        "la coupe après le clip {clip_id} a déjà la transition {} : retire-la d'abord",
                        t.id
                    ));
                }
                // Poignées et place dans les clips : vérifiées par `check_transitions`.
                let id = self.alloc();
                self.track_mut(pos).transitions.push(Transition {
                    id,
                    kind: kind.clone(),
                    left: *clip_id,
                    right,
                    duration,
                    align: *align,
                    params: params.clone(),
                });
                Ok(vec![id])
            }

            Command::RemoveTransition { transition_id } => {
                for track in self.sequences.iter_mut().flat_map(|s| &mut s.tracks) {
                    if let Some(i) = track.transitions.iter().position(|t| t.id == *transition_id) {
                        if track.locked {
                            return err(format!("piste {} verrouillée", track.id));
                        }
                        track.transitions.remove(i);
                        return Ok(vec![]);
                    }
                }
                err(format!("transition {transition_id} introuvable"))
            }

            Command::AddMarker { sequence_id, clip_id, time, duration, name, note, color } => {
                if *duration < Time::ZERO {
                    return err("la durée d'un repère ne peut pas être négative");
                }
                let make = |id: Id, fps: Fps| Marker {
                    id,
                    time: fps.snap(*time),
                    duration: fps.snap(*duration),
                    name: name.clone(),
                    note: note.clone(),
                    color: *color,
                };
                match (sequence_id, clip_id) {
                    (Some(_), Some(_)) => {
                        err("indiquer `sequence_id` ou `clip_id`, pas les deux : un clip connaît déjà sa séquence")
                    }
                    (None, Some(clip_id)) => {
                        let (pos, ci) = self.locate_clip(*clip_id)?;
                        let fps = self.fps(pos);
                        let clip_duration = self.track(pos).clips[ci].duration;
                        let marker = make(self.alloc(), fps);
                        if marker.time < Time::ZERO || marker.time + marker.duration > clip_duration {
                            return err(format!(
                                "le repère doit tenir dans le clip : entre 0 et {:.3}s, relatif à son début",
                                clip_duration.as_secs()
                            ));
                        }
                        let id = marker.id;
                        insert_marker(&mut self.track_mut(pos).clips[ci].markers, marker);
                        Ok(vec![id])
                    }
                    (sequence_id, None) => {
                        let si = self.seq_index(*sequence_id)?;
                        let marker = make(self.alloc(), self.sequences[si].settings.fps);
                        if marker.time < Time::ZERO {
                            return err("un repère ne peut pas être avant 0");
                        }
                        let id = marker.id;
                        insert_marker(&mut self.sequences[si].markers, marker);
                        Ok(vec![id])
                    }
                }
            }

            Command::RemoveMarker { marker_id } => {
                for seq in &mut self.sequences {
                    if let Some(i) = seq.markers.iter().position(|m| m.id == *marker_id) {
                        seq.markers.remove(i);
                        return Ok(vec![]);
                    }
                    for track in &mut seq.tracks {
                        for clip in &mut track.clips {
                            if let Some(i) = clip.markers.iter().position(|m| m.id == *marker_id) {
                                if track.locked {
                                    return err(format!("piste {} verrouillée", track.id));
                                }
                                clip.markers.remove(i);
                                return Ok(vec![]);
                            }
                        }
                    }
                }
                err(format!("repère {marker_id} introuvable"))
            }

            Command::SetClipProp { clip_id, name, value } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let kind = self.track(pos).kind;
                let clip = &mut self.track_mut(pos).clips[ci];
                check_prop(name, kind, clip.source, value).map_err(EditError)?;
                clip.props.insert(name.clone(), Param::Static(value.clone()));
                self.check_ramp(*clip_id, name)?;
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
                self.check_ramp(*clip_id, prop)?;
                Ok(vec![])
            }

            Command::SetClipAnimation { clip_id, prop, keys } => {
                if keys.is_empty() {
                    return err("au moins une image clé (pour une valeur fixe : set_clip_prop)");
                }
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let (kind, fps) = (self.track(pos).kind, self.fps(pos));
                let clip = &mut self.track_mut(pos).clips[ci];
                let mut param = Param::Animated(Vec::new());
                for key in keys {
                    key.interp.check().map_err(EditError)?;
                    check_prop(prop, kind, clip.source, &key.value).map_err(EditError)?;
                    let time = fps.snap(key.time);
                    check_key_time(time, clip.duration)?;
                    param.set_key(prop, Keyframe { time, ..key.clone() }).map_err(EditError)?;
                }
                clip.props.insert(prop.clone(), param);
                self.check_ramp(*clip_id, prop)?;
                Ok(vec![])
            }

            Command::AddMask { clip_id, shape, mode, inverted, props } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                if self.track(pos).kind != TrackKind::Video {
                    return err("un masque va sur un clip d'une piste vidéo");
                }
                for (name, value) in props {
                    check_mask_prop(name, *shape, value).map_err(EditError)?;
                }
                let id = self.alloc();
                let props = props.iter().map(|(k, v)| (k.clone(), Param::Static(v.clone()))).collect();
                let mask = Mask { id, shape: *shape, mode: *mode, inverted: *inverted, props };
                self.track_mut(pos).clips[ci].masks.push(mask);
                Ok(vec![id])
            }

            Command::RemoveMask { clip_id, mask_id } => {
                self.mask_mut(*clip_id, *mask_id)?;
                let (pos, ci) = self.locate_clip(*clip_id)?;
                self.track_mut(pos).clips[ci].masks.retain(|m| m.id != *mask_id);
                Ok(vec![])
            }

            Command::SetMask { clip_id, mask_id, mode, inverted } => {
                if mode.is_none() && inverted.is_none() {
                    return err("rien à changer : donner `mode` ou `inverted`");
                }
                let (mask, _, _) = self.mask_mut(*clip_id, *mask_id)?;
                if let Some(mode) = mode {
                    mask.mode = *mode;
                }
                if let Some(inverted) = inverted {
                    mask.inverted = *inverted;
                }
                Ok(vec![])
            }

            Command::SetMaskProp { clip_id, mask_id, name, value } => {
                let (mask, _, _) = self.mask_mut(*clip_id, *mask_id)?;
                check_mask_prop(name, mask.shape, value).map_err(EditError)?;
                mask.props.insert(name.clone(), Param::Static(value.clone()));
                Ok(vec![])
            }

            Command::SetMaskAnimation { clip_id, mask_id, prop, keys } => {
                if keys.is_empty() {
                    return err("au moins une image clé (pour une valeur fixe : set_mask_prop)");
                }
                let (mask, duration, fps) = self.mask_mut(*clip_id, *mask_id)?;
                let mut param = Param::Animated(Vec::new());
                for key in keys {
                    key.interp.check().map_err(EditError)?;
                    check_mask_prop(prop, mask.shape, &key.value).map_err(EditError)?;
                    let time = fps.snap(key.time);
                    check_key_time(time, duration)?;
                    param.set_key(prop, Keyframe { time, ..key.clone() }).map_err(EditError)?;
                }
                mask.props.insert(prop.clone(), param);
                Ok(vec![])
            }

            Command::RemoveClipKeyframe { clip_id, prop, time } => {
                let (pos, ci) = self.locate_clip(*clip_id)?;
                let fps = self.fps(pos);
                remove_key(&mut self.track_mut(pos).clips[ci].props, "propriété", prop, fps.snap(*time))?;
                self.check_ramp(*clip_id, prop)?;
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

/// Recule les images clés et les repères du clip de `by` (son début a avancé
/// d'autant) : ils restent accrochés au contenu.
/// La durée (sur la grille) qu'il faut au clip, avec sa rampe, pour parcourir
/// `span` de source : la plus proche, par dichotomie sur le nombre d'images.
fn duration_covering(clip: &Clip, span: Time, fps: Fps) -> Res<Time> {
    let at = |n: i64| clip.travel(fps.frames_to_time(n));
    // Une rampe qui reste à 0 n'avance plus : on s'arrête à 24 h d'images.
    let cap = (fps.num as i64 * 86_400 / fps.den.max(1) as i64).max(1);
    let mut hi = 1i64;
    while at(hi) < span {
        if hi >= cap {
            return err("avec cette rampe, le clip n'avance pas assez : impossible de garder le même contenu");
        }
        hi = (hi * 2).min(cap);
    }
    let mut lo = 0i64;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if at(mid) < span {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let n = if lo > 0 && span - at(lo) < at(hi) - span { lo } else { hi };
    Ok(fps.frames_to_time(n))
}

fn shift_keyframes(clip: &mut Clip, by: Time) {
    let effect_params = clip.effects.iter_mut().flat_map(|e| e.params.values_mut());
    let mask_props = clip.masks.iter_mut().flat_map(|m| m.props.values_mut());
    for param in effect_params.chain(clip.props.values_mut()).chain(mask_props) {
        if let Param::Animated(keys) = param {
            for key in keys {
                key.time = key.time - by;
            }
        }
    }
    for marker in &mut clip.markers {
        marker.time = marker.time - by;
    }
}

/// Les faits d'un média (venus de l'analyse du fichier) sont-ils cohérents
/// avec son type ? Rend le média complété (durée d'une image, son).
fn checked_media(mut media: Media) -> Res<Media> {
    if media.path.trim().is_empty() {
        return err("chemin de média vide");
    }
    media.duration = match (media.kind, media.duration) {
        (MediaKind::Image, _) => None,
        (_, Some(d)) if d > Time::ZERO => Some(d),
        _ => return err("la durée du média est requise pour une vidéo ou un son"),
    };
    match (media.width, media.height) {
        (Some(0), _) | (_, Some(0)) => return err("largeur et hauteur doivent être positives"),
        (Some(_), None) | (None, Some(_)) => return err("donner la largeur et la hauteur ensemble"),
        _ => {}
    }
    if media.fps.is_some_and(|f| f.num == 0 || f.den == 0) {
        return err("cadence invalide (num et den doivent être positifs)");
    }
    media.has_audio = match media.kind {
        MediaKind::Audio => {
            if media.width.is_some() || media.fps.is_some() {
                return err("un son n'a ni dimensions ni cadence d'images");
            }
            if media.has_audio == Some(false) {
                return err("un fichier son a forcément du son");
            }
            Some(true)
        }
        MediaKind::Image => {
            if media.fps.is_some() {
                return err("une image fixe n'a pas de cadence");
            }
            if media.has_audio == Some(true) {
                return err("une image fixe n'a pas de son");
            }
            Some(false)
        }
        MediaKind::Video => media.has_audio,
    };
    Ok(media)
}

fn check_speed(speed: Speed) -> Res<()> {
    let abs = speed.0.unsigned_abs();
    if abs < Speed::MIN.0 as u64 || abs > Speed::MAX.0 as u64 {
        return err("la vitesse doit être entre 0.01 et 100, ou entre -100 et -0.01 pour lire à l'envers");
    }
    Ok(())
}

/// Paramètre venu de l'extérieur, revérifié : chaque valeur passe `check`,
/// les clés sont recalées sur la grille et reposées une à une (types
/// homogènes, ordre, pas de doublon).
fn checked_param(name: &str, param: &Param, fps: Fps, check: impl Fn(&Value) -> Result<(), String>) -> Res<Param> {
    match param {
        Param::Static(value) => {
            check(value).map_err(EditError)?;
            Ok(Param::Static(value.clone()))
        }
        Param::Animated(keys) if keys.is_empty() => err(format!("`{name}` est animé mais n'a aucune image clé")),
        Param::Animated(keys) => {
            let mut out = Param::Animated(Vec::new());
            for key in keys {
                check(&key.value).map_err(EditError)?;
                key.interp.check().map_err(EditError)?;
                let key = Keyframe { time: fps.snap(key.time), ..key.clone() };
                out.set_key(name, key).map_err(EditError)?;
            }
            Ok(out)
        }
    }
}

/// Garde les repères triés par instant.
fn insert_marker(markers: &mut Vec<Marker>, marker: Marker) {
    let at = markers.partition_point(|m| m.time <= marker.time);
    markers.insert(at, marker);
}
