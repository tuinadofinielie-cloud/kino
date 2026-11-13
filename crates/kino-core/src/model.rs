use crate::time::{Fps, Time};
use crate::value::Param;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = u64;

/// Le document complet. Il ne contient que des métadonnées (jamais de pixels),
/// donc il est léger : on peut le cloner à chaque commande pour l'undo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Version du format de fichier, voir `format.rs`.
    pub format_version: u32,
    pub name: String,
    pub media: Vec<Media>,
    /// Jamais vide. La première est la séquence principale, celle que visent
    /// les commandes qui ne précisent pas de séquence.
    pub sequences: Vec<Sequence>,
    pub(crate) next_id: Id,
}

/// Une timeline : ses réglages et ses pistes. Un projet en a plusieurs, et
/// une séquence peut servir de source à un clip d'une autre (précomposition).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub id: Id,
    pub name: String,
    pub settings: Settings,
    pub tracks: Vec<Track>,
}

impl Sequence {
    /// Fin du dernier clip, toutes pistes confondues.
    pub fn duration(&self) -> Time {
        self.tracks.iter().filter_map(|t| t.clips.last()).map(Clip::end).max().unwrap_or(Time::ZERO)
    }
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

/// D'où vient le contenu d'un clip. En JSON : `{"media": 3}`,
/// `{"sequence": 7}` ou `{"generator": "solid"}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Un fichier de la bibliothèque.
    Media(Id),
    /// Une autre séquence du projet, jouée comme un seul clip (précomposition).
    Sequence(Id),
    /// Un contenu fabriqué par Kino, sans fichier.
    Generator(Generator),
}

impl Source {
    pub fn media_id(self) -> Option<Id> {
        match self {
            Source::Media(id) => Some(id),
            _ => None,
        }
    }
}

/// Les contenus que Kino fabrique lui-même. Leurs réglages (couleur, texte)
/// sont des propriétés du clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Generator {
    /// Couleur unie sur toute l'image.
    Solid,
    /// Texte (titre, sous-titre).
    Text,
    /// Calque d'effets : n'a pas d'image à lui, ses effets s'appliquent à
    /// tout ce qui se trouve en dessous.
    Adjustment,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    /// Ce que le clip montre ou fait entendre.
    pub source: Source,
    /// Position sur la timeline.
    pub start: Time,
    pub duration: Time,
    /// Point d'entrée dans la source (toujours 0 pour une image fixe ou un générateur).
    pub source_in: Time,
    pub effects: Vec<Effect>,
    /// Propriétés changées (position, opacité, volume…), voir `props.rs`.
    /// Les absentes ont leur valeur par défaut : lire avec `Clip::prop`.
    #[serde(default)]
    pub props: BTreeMap<String, Param>,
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

impl Project {
    pub fn new(name: impl Into<String>) -> Project {
        let settings = Settings { width: 1920, height: 1080, fps: Fps::new(30, 1), sample_rate: 48_000 };
        let main = Sequence { id: 1, name: "Séquence 1".into(), settings, tracks: Vec::new() };
        Project {
            format_version: crate::format::FORMAT_VERSION,
            name: name.into(),
            media: Vec::new(),
            sequences: vec![main],
            next_id: 2,
        }
    }

    /// La séquence principale (la première).
    pub fn main(&self) -> &Sequence {
        &self.sequences[0]
    }

    pub fn sequence(&self, id: Id) -> Option<&Sequence> {
        self.sequences.iter().find(|s| s.id == id)
    }

    pub fn media(&self, id: Id) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id)
    }

    fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.sequences.iter().flat_map(|s| &s.tracks).flat_map(|t| &t.clips)
    }

    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.clips().find(|c| c.id == id)
    }

    pub fn effect(&self, id: Id) -> Option<&Effect> {
        self.clips().flat_map(|c| &c.effects).find(|e| e.id == id)
    }
}
