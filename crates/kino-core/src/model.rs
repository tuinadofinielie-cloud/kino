use crate::time::{Fps, Time};
use crate::value::{Interp, Keyframe, Param, Value};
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
    /// Repères sur la timeline (chapitres, passages à revoir…).
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// Une image fixe (document photo) : ses pistes sont des calques, chaque clip dure une image et commence à 0.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
}

/// Un repère nommé, sur une séquence ou sur un clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: Id,
    /// Sur une séquence : position sur la timeline. Sur un clip : relatif à
    /// son début, et le repère suit le contenu quand on rogne.
    pub time: Time,
    /// 0 = un instant ; sinon une plage.
    #[serde(default)]
    pub duration: Time,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: MarkerColor,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerColor {
    #[default]
    Blue,
    Red,
    Orange,
    Yellow,
    Green,
    Purple,
    White,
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
    /// Ce qui est dit dans le média (commande `SetTranscript`), en temps du média.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<crate::transcript::Transcript>,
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
    /// Transitions entre deux clips bord à bord de cette piste.
    #[serde(default)]
    pub transitions: Vec<Transition>,
}

/// Passage d'un clip au suivant (fondu enchaîné, volet…), posé sur la coupe
/// entre deux clips bord à bord. Pendant la transition, chaque clip montre
/// du contenu de sa source au-delà de son bord (les « poignées ») : il faut
/// donc que la source en ait.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub id: Id,
    /// Nom de la transition (ex. "cross_dissolve") ; comme pour un effet, le
    /// moteur de rendu le reliera à un shader.
    pub kind: String,
    /// Le clip qui finit à la coupe et celui qui commence.
    pub left: Id,
    pub right: Id,
    pub duration: Time,
    #[serde(default)]
    pub align: CutAlign,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
}

impl Transition {
    /// Part de la transition avant la coupe.
    pub fn before(&self) -> Time {
        match self.align {
            CutAlign::Center => Time(self.duration.0 / 2),
            CutAlign::StartAtCut => Time::ZERO,
            CutAlign::EndAtCut => self.duration,
        }
    }

    /// Part de la transition après la coupe.
    pub fn after(&self) -> Time {
        self.duration - self.before()
    }
}

/// Place d'une transition par rapport à la coupe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutAlign {
    /// À cheval : demande du contenu après la fin du clip de gauche et avant
    /// le début de celui de droite.
    #[default]
    Center,
    /// Commence à la coupe : seul le clip de gauche doit se prolonger.
    StartAtCut,
    /// Finit à la coupe : seul le clip de droite doit commencer plus tôt.
    EndAtCut,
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
    /// Vitesse de lecture ; la source parcourue est `span()`, pas `duration`.
    #[serde(default)]
    pub speed: Speed,
    /// Groupe de liaison (ex. l'image et le son d'une même prise) : les clips
    /// qui partagent ce numéro se déplacent, se rognent et se coupent ensemble.
    /// Un groupe a toujours au moins deux clips, tous dans la même séquence.
    #[serde(default)]
    pub link: Option<Id>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// Masques, dans l'ordre où ils se combinent (format 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
}

/// La forme d'un masque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskShape {
    /// Rectangle (`center`, `size`, coins arrondis `roundness`).
    Rectangle,
    /// Ellipse inscrite dans `size`, autour de `center`.
    Ellipse,
    /// Tracé de Bézier fermé (`path`).
    Path,
}

/// Comment un masque se combine avec ceux d'avant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskMode {
    /// Ajoute sa zone (union).
    #[default]
    Add,
    /// Retire sa zone.
    Subtract,
    /// Ne garde que ce qui est aussi dans sa zone.
    Intersect,
}

/// Une zone du calque qui reste visible. Les coordonnées sont en pixels du
/// calque (son image avant transformation), depuis son centre, y vers le bas :
/// le masque suit le calque quand il bouge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    /// Unique dans le clip.
    pub id: Id,
    pub shape: MaskShape,
    #[serde(default)]
    pub mode: MaskMode,
    /// Garde l'extérieur au lieu de l'intérieur.
    #[serde(default)]
    pub inverted: bool,
    /// Propriétés changées (voir `MASK_PROPS`) ; les absentes ont leur valeur par défaut.
    #[serde(default)]
    pub props: BTreeMap<String, Param>,
}

impl Clip {
    pub fn end(&self) -> Time {
        self.start + self.duration
    }

    /// Longueur de source parcourue : `[source_in, source_in + span)`.
    pub fn span(&self) -> Time {
        self.travel(self.duration)
    }

    /// Source parcourue (sens ignoré) entre le début du clip et son instant
    /// `t` (négatif : avant le début) : la vitesse du clip fois l'intégrale de
    /// sa rampe `speed_ramp`.
    pub fn travel(&self, t: Time) -> Time {
        self.speed.scale(ramp_integral(self.props.get("speed_ramp"), t))
    }

    /// Instant de la source montré à l'instant `t` du clip (relatif à son début).
    /// À l'envers, `t = 0` tombe sur la fin (exclue) de la plage : le moteur de
    /// rendu montre alors l'image qui s'achève à cet instant.
    pub fn source_time(&self, t: Time) -> Time {
        if self.speed.is_reversed() {
            self.source_in + self.span() - self.travel(t)
        } else {
            self.source_in + self.travel(t)
        }
    }

    /// Vrai si le clip a une rampe de vitesse (`speed_ramp` autre que 1).
    pub fn has_ramp(&self) -> bool {
        match self.props.get("speed_ramp") {
            None => false,
            Some(Param::Static(Value::Number(v))) => *v != 1.0,
            Some(_) => true,
        }
    }
}

/// Sous-intervalles de la méthode de Simpson pour un segment de rampe courbe.
const RAMP_STEPS: i128 = 32;

/// `∫₀ᵗ rampe`, en ticks : la rampe (rapport de vitesse, 1 = normal) est
/// absente (1), fixe, ou animée. Calcul en entiers : vitesses en millionièmes
/// ([`Speed`]) ; exact par morceaux fixes et linéaires, méthode de Simpson
/// (32 pas, vitesses arrondies au millionième) pour les autres courbes. Le
/// résultat ne dépend que des clés : deux appels donnent les mêmes ticks.
pub(crate) fn ramp_integral(ramp: Option<&Param>, t: Time) -> Time {
    let keys = match ramp {
        None => return t,
        Some(Param::Static(v)) => return Speed(speed_of(v)).scale(t),
        Some(Param::Animated(keys)) if !keys.is_empty() => keys,
        Some(Param::Animated(_)) => return t,
    };
    Time((area_to(keys, t.0 as i128) - area_to(keys, 0)) as i64)
}

/// Une valeur de rampe en millionièmes, jamais négative.
fn speed_of(v: &Value) -> i64 {
    match v {
        Value::Number(n) => Speed::from_ratio(n.max(0.0)).0,
        _ => Speed::NORMAL.0,
    }
}

/// `∫` de la rampe depuis la première clé jusqu'à `x` (ticks ; négatif avant
/// elle). Avant la première clé et après la dernière, la rampe garde leur valeur.
fn area_to(keys: &[Keyframe], x: i128) -> i128 {
    const UNIT: i128 = 1_000_000;
    let first = &keys[0];
    let t0 = first.time.0 as i128;
    if x <= t0 {
        return (x - t0) * speed_of(&first.value) as i128 / UNIT;
    }
    let mut total = 0i128;
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (ta, tb) = (a.time.0 as i128, b.time.0 as i128);
        let y = x.min(tb);
        let dt = y - ta;
        let (va, vb) = (speed_of(&a.value) as i128, speed_of(&b.value) as i128);
        total += match a.interp {
            Interp::Hold => dt * va / UNIT,
            Interp::Linear => (va * dt + (vb - va) * dt * dt / (2 * (tb - ta))) / UNIT,
            interp => {
                // Simpson sur [ta, y] : poids 1, 4, 2, 4, …, 4, 1.
                let len = (tb - ta) as f64;
                let at = |u: i128| {
                    let v = a.value.lerp(&b.value, interp.ease((u - ta) as f64 / len));
                    speed_of(&v) as i128
                };
                let mut sum = 0i128;
                for j in 0..=RAMP_STEPS {
                    let w = if j == 0 || j == RAMP_STEPS {
                        1
                    } else if j % 2 == 1 {
                        4
                    } else {
                        2
                    };
                    sum += w * at(ta + dt * j / RAMP_STEPS);
                }
                dt * sum / (3 * RAMP_STEPS * UNIT)
            }
        };
        if x <= tb {
            return total;
        }
    }
    let last = &keys[keys.len() - 1];
    total + (x - last.time.0 as i128) * speed_of(&last.value) as i128 / UNIT
}

/// Vitesse de lecture d'un clip, en millionièmes : un entier, pour que le
/// calcul des temps reste exact. 1 000 000 = vitesse normale, 500 000 =
/// ralenti de moitié, négatif = à l'envers. En JSON : le rapport (`0.5`, `-1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speed(pub i64);

impl Speed {
    pub const NORMAL: Speed = Speed(1_000_000);
    /// Bornes de la valeur absolue : de 0,01 à 100.
    pub const MIN: Speed = Speed(10_000);
    pub const MAX: Speed = Speed(100_000_000);

    pub fn from_ratio(ratio: f64) -> Speed {
        Speed((ratio * 1e6).round() as i64)
    }

    pub fn ratio(self) -> f64 {
        self.0 as f64 / 1e6
    }

    pub fn is_reversed(self) -> bool {
        self.0 < 0
    }

    /// Durée de source parcourue pendant `t` de timeline (sens ignoré).
    pub fn scale(self, t: Time) -> Time {
        Time((t.0 as i128 * self.0.unsigned_abs() as i128 / 1_000_000) as i64)
    }

    /// Durée de timeline nécessaire pour parcourir `span` de source.
    pub fn duration_for(self, span: Time) -> Time {
        Time((span.0 as i128 * 1_000_000 / self.0.unsigned_abs().max(1) as i128) as i64)
    }
}

impl Default for Speed {
    fn default() -> Speed {
        Speed::NORMAL
    }
}

impl Serialize for Speed {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(self.ratio())
    }
}

impl<'de> Deserialize<'de> for Speed {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Speed, D::Error> {
        let ratio = f64::deserialize(d)?;
        if !ratio.is_finite() {
            return Err(serde::de::Error::custom("vitesse invalide"));
        }
        Ok(Speed::from_ratio(ratio))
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
        let main = Sequence {
            id: 1,
            name: "Séquence 1".into(),
            settings,
            tracks: Vec::new(),
            markers: Vec::new(),
            still: false,
        };
        Project {
            format_version: crate::format::FORMAT_VERSION,
            name: name.into(),
            media: Vec::new(),
            sequences: vec![main],
            next_id: 2,
        }
    }

    /// Un projet photo : la séquence principale est une image fixe de `width` × `height`, avec un calque « Fond »
    /// de couleur unie blanche.
    pub fn new_photo(name: impl Into<String>, width: u32, height: u32) -> Result<Project, crate::EditError> {
        let mut editor = crate::Editor::new(Project::new(name));
        editor.apply(crate::Command::AddPhotoDocument { name: None, width, height, background: None, main: true })?;
        let mut p = editor.project().clone();
        // La séquence vidéo vide d'origine n'a plus lieu d'être.
        p.sequences.retain(|s| s.still);
        Ok(p)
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

    pub(crate) fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.sequences.iter().flat_map(|s| &s.tracks).flat_map(|t| &t.clips)
    }

    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.clips().find(|c| c.id == id)
    }

    pub fn effect(&self, id: Id) -> Option<&Effect> {
        self.clips().flat_map(|c| &c.effects).find(|e| e.id == id)
    }

    /// Un repère de séquence ou de clip.
    pub fn marker(&self, id: Id) -> Option<&Marker> {
        let on_seqs = self.sequences.iter().flat_map(|s| &s.markers);
        on_seqs.chain(self.clips().flat_map(|c| &c.markers)).find(|m| m.id == id)
    }

    pub fn transition(&self, id: Id) -> Option<&Transition> {
        self.sequences.iter().flat_map(|s| &s.tracks).flat_map(|t| &t.transitions).find(|t| t.id == id)
    }
}
