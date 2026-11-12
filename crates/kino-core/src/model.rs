use crate::time::{Fps, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = u64;

/// Le document complet. Il ne contient que des métadonnées (jamais de pixels),
/// donc il est léger : on peut le cloner à chaque commande pour l'undo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub settings: Settings,
    pub media: Vec<Media>,
    pub tracks: Vec<Track>,
    pub(crate) next_id: Id,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub sample_rate: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub id: Id,
    pub path: String,
    pub kind: MediaKind,
    /// `None` pour une image fixe.
    pub duration: Option<Time>,
    // Les champs suivants viennent de l'analyse du fichier (ffprobe), faite
    // par l'appelant : le cœur ne lit pas les médias. `#[serde(default)]` :
    // les projets enregistrés avant leur arrivée s'ouvrent toujours.
    /// Dimensions affichées (rotation comprise) ; `None` pour un son ou si inconnues.
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// Cadence d'une vidéo ; `None` pour une image, un son, ou si inconnue.
    #[serde(default)]
    pub fps: Option<Fps>,
    /// `None` = inconnu (ancien projet, ou import sans analyse) : on ne refuse
    /// alors rien, faute de savoir.
    #[serde(default)]
    pub has_audio: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
}

impl TrackKind {
    pub fn accepts(self, media: &Media) -> bool {
        match self {
            TrackKind::Video => matches!(media.kind, MediaKind::Video | MediaKind::Image),
            // Une piste audio peut porter le son d'une vidéo, si elle en a un.
            TrackKind::Audio => match media.kind {
                MediaKind::Audio => true,
                MediaKind::Video => media.has_audio != Some(false),
                MediaKind::Image => false,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub locked: bool,
    /// Toujours triés par `start`, sans chevauchement.
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    pub media_id: Id,
    /// Position sur la timeline.
    pub start: Time,
    pub duration: Time,
    /// Point d'entrée dans le média source.
    pub source_in: Time,
    pub effects: Vec<Effect>,
}

impl Clip {
    pub fn end(&self) -> Time {
        self.start + self.duration
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub id: Id,
    /// Nom de l'effet (ex. "gaussian_blur"). Le moteur de rendu le reliera
    /// à un shader ; le cœur ne fait que stocker.
    pub kind: String,
    pub params: BTreeMap<String, Param>,
}

/// Un paramètre est soit fixe, soit animé par des images clés.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Param {
    Static(f64),
    Animated(Vec<Keyframe>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interp {
    Hold,
    #[default]
    Linear,
    Smooth,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Relatif au début du clip.
    pub time: Time,
    pub value: f64,
    pub interp: Interp,
}

impl Param {
    /// Valeur du paramètre à l'instant `t` (relatif au début du clip).
    pub fn sample(&self, t: Time) -> f64 {
        let keys = match self {
            Param::Static(v) => return *v,
            Param::Animated(keys) => keys,
        };
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return 0.0;
        };
        if t <= first.time {
            return first.value;
        }
        if t >= last.time {
            return last.value;
        }
        let i = keys.partition_point(|k| k.time <= t);
        let (a, b) = (&keys[i - 1], &keys[i]);
        let x = (t - a.time).0 as f64 / (b.time - a.time).0 as f64;
        let x = match a.interp {
            Interp::Hold => 0.0,
            Interp::Linear => x,
            Interp::Smooth => x * x * (3.0 - 2.0 * x),
        };
        a.value + (b.value - a.value) * x
    }
}

impl Project {
    pub fn new(name: impl Into<String>) -> Project {
        Project {
            name: name.into(),
            settings: Settings { width: 1920, height: 1080, fps: Fps::new(30, 1), sample_rate: 48_000 },
            media: Vec::new(),
            tracks: Vec::new(),
            next_id: 1,
        }
    }

    /// Fin du dernier clip, toutes pistes confondues.
    pub fn duration(&self) -> Time {
        self.tracks.iter().filter_map(|t| t.clips.last()).map(Clip::end).max().unwrap_or(Time::ZERO)
    }

    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id)
    }

    pub fn effect(&self, id: Id) -> Option<&Effect> {
        self.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| &c.effects).find(|e| e.id == id)
    }
}
