//! Propriétés d'un clip : transformation, opacité et fusion pour l'image,
//! volume et panoramique pour le son, réglages des générateurs.
//!
//! Contrairement aux paramètres d'effet (dont le sens vient du manifeste de
//! l'effet), le cœur connaît ces propriétés : la table `CLIP_PROPS` dit leur
//! type, leur valeur par défaut, leurs bornes et à quels clips elles vont.
//! Un clip ne stocke que celles qu'on a changées.

use crate::model::{Clip, Generator, Mask, MaskShape, Source, TrackKind};
use crate::time::Time;
use crate::value::{Color, PathPoint, Point, Value};

/// Les caches acceptés par `matte` : le calque de la piste juste au-dessus
/// sert de cache (et n'est plus dessiné lui-même).
pub const MATTES: &[&str] = &["none", "alpha", "alpha_inverted", "luma", "luma_inverted"];

/// Les modes de fusion acceptés par `blend_mode`.
pub const BLEND_MODES: &[&str] = &["normal", "add", "multiply", "screen", "overlay", "darken", "lighten", "difference"];

/// À quels clips une propriété s'applique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropGroup {
    /// Tout clip d'une piste vidéo.
    Visual,
    /// Tout clip d'une piste audio.
    Audio,
    /// Les clips de ces générateurs.
    Generator(&'static [Generator]),
    /// Tout clip dont la source défile (vidéo, son, séquence), sur toute piste.
    Timed,
}

#[derive(Clone, Copy, Debug)]
enum Default {
    Number(f64),
    Point(f64, f64),
    Color(f64, f64, f64, f64),
    Text(&'static str),
    /// Un carré de 200 px autour du centre.
    Square,
}

impl Default {
    fn value(self) -> Value {
        match self {
            Default::Number(n) => Value::Number(n),
            Default::Point(x, y) => Value::Point(Point { x, y }),
            Default::Color(r, g, b, a) => Value::Color(Color { r, g, b, a }),
            Default::Text(t) => Value::Text(t.into()),
            Default::Square => Value::Path(
                [(-100.0, -100.0), (100.0, -100.0), (100.0, 100.0), (-100.0, 100.0)]
                    .map(|(x, y)| PathPoint::corner(x, y))
                    .to_vec(),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Rule {
    Any,
    Between(f64, f64),
    Positive,
    OneOf(&'static [&'static str]),
    /// Un tracé d'au moins trois sommets.
    Path,
}

impl Rule {
    /// La valeur a-t-elle le bon type (celui de `default`) et respecte-t-elle la règle ?
    fn check(self, name: &str, default: Default, value: &Value) -> Result<(), String> {
        let expected = default.value();
        if value.type_name() != expected.type_name() {
            return Err(format!("`{name}` attend un {}, pas un {}", expected.type_name(), value.type_name()));
        }
        value.check()?;
        match (self, value) {
            (Rule::Between(lo, hi), Value::Number(n)) if !(lo..=hi).contains(n) => {
                Err(format!("`{name}` doit être entre {lo} et {hi}"))
            }
            (Rule::Positive, Value::Number(n)) if *n <= 0.0 => Err(format!("`{name}` doit être positif")),
            (Rule::OneOf(list), Value::Text(t)) if !list.contains(&t.as_str()) => {
                Err(format!("`{name}` : « {t} » inconnu, choisir parmi {}", list.join(", ")))
            }
            (Rule::Path, Value::Path(points)) if points.len() < 3 => {
                Err(format!("`{name}` : un tracé a au moins trois sommets ({} donnés)", points.len()))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug)]
pub struct PropSpec {
    pub name: &'static str,
    pub group: PropGroup,
    /// Pour les agents et l'inspecteur : sens et unité.
    pub description: &'static str,
    default: Default,
    rule: Rule,
}

pub static CLIP_PROPS: &[PropSpec] = &[
    PropSpec {
        name: "position",
        group: PropGroup::Visual,
        description: "point, décalage du clip depuis le centre de l'image, en pixels de la séquence \
                      (x vers la droite, y vers le bas) ; défaut {x: 0, y: 0}",
        default: Default::Point(0.0, 0.0),
        rule: Rule::Any,
    },
    PropSpec {
        name: "scale",
        group: PropGroup::Visual,
        description: "point, échelle horizontale et verticale (1 = taille d'origine, négatif = miroir) ; \
                      défaut {x: 1, y: 1}",
        default: Default::Point(1.0, 1.0),
        rule: Rule::Any,
    },
    PropSpec {
        name: "rotation",
        group: PropGroup::Visual,
        description: "nombre, rotation en degrés dans le sens horaire ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Any,
    },
    PropSpec {
        name: "anchor",
        group: PropGroup::Visual,
        description: "point autour duquel le clip tourne et s'agrandit, décalage depuis son centre en pixels \
                      du clip ; défaut {x: 0, y: 0}",
        default: Default::Point(0.0, 0.0),
        rule: Rule::Any,
    },
    PropSpec {
        name: "opacity",
        group: PropGroup::Visual,
        description: "nombre de 0 (invisible) à 1 (opaque) ; défaut 1",
        default: Default::Number(1.0),
        rule: Rule::Between(0.0, 1.0),
    },
    PropSpec {
        name: "blend_mode",
        group: PropGroup::Visual,
        description: "texte, mélange avec ce qui est en dessous : normal, add, multiply, screen, overlay, \
                      darken, lighten, difference ; défaut normal ; ne s'anime pas",
        default: Default::Text("normal"),
        rule: Rule::OneOf(BLEND_MODES),
    },
    PropSpec {
        name: "speed_ramp",
        group: PropGroup::Timed,
        description: "nombre de 0 à 100, multiplie la vitesse du clip (`set_clip_speed`) à chaque instant : animé, \
                      il donne une rampe de vitesse (ex. clés 1 → 0.2 → 1 en `smooth` : un ralenti qui arrive et \
                      repart en douceur) ; 0 = image arrêtée. La durée du clip ne change pas, la source parcourue \
                      si : elle doit tenir dans le média. Une vidéo et son son liés se règlent chacun ; défaut 1",
        default: Default::Number(1.0),
        rule: Rule::Between(0.0, 100.0),
    },
    PropSpec {
        name: "matte",
        group: PropGroup::Visual,
        description: "texte, cache pris sur le calque de la piste vidéo juste au-dessus (qui n'est alors plus \
                      dessiné) : none, alpha (visible où le cache est opaque), alpha_inverted, luma (visible où \
                      le cache est clair), luma_inverted ; défaut none ; ne s'anime pas",
        default: Default::Text("none"),
        rule: Rule::OneOf(MATTES),
    },
    PropSpec {
        name: "motion_blur",
        group: PropGroup::Visual,
        description: "nombre de 0 à 720, angle d'obturateur en degrés pour le flou de mouvement : 0 = aucun, 180 = \
                      le flou d'une caméra (obturateur ouvert la moitié de l'image), 360 = toute l'image ; seul le \
                      mouvement du calque (position, échelle, rotation) est flouté ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(0.0, 720.0),
    },
    PropSpec {
        name: "volume",
        group: PropGroup::Audio,
        description: "nombre, gain en décibels de -96 à +24 (0 = inchangé, -6 = environ moitié) ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(-96.0, 24.0),
    },
    PropSpec {
        name: "pan",
        group: PropGroup::Audio,
        description: "nombre, panoramique de -1 (tout à gauche) à 1 (tout à droite) ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(-1.0, 1.0),
    },
    PropSpec {
        name: "color",
        group: PropGroup::Generator(&[Generator::Solid, Generator::Text]),
        description: "couleur d'une couleur unie ou d'un texte ; défaut blanc {r: 1, g: 1, b: 1, a: 1}",
        default: Default::Color(1.0, 1.0, 1.0, 1.0),
        rule: Rule::Any,
    },
    PropSpec {
        name: "text",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "texte affiché par un générateur de texte ; défaut vide ; ne s'anime pas",
        default: Default::Text(""),
        rule: Rule::Any,
    },
    PropSpec {
        name: "font_size",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nombre, taille du texte en pixels de la séquence, positive ; défaut 72",
        default: Default::Number(72.0),
        rule: Rule::Positive,
    },
    PropSpec {
        name: "font",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nom de la famille de police installée (ex. \"Arial\", \"Segoe UI\") ; vide = police par \
                      défaut du système ; une police absente est remplacée par celle par défaut ; ne s'anime pas",
        default: Default::Text(""),
        rule: Rule::Any,
    },
    PropSpec {
        name: "weight",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nombre, graisse de 100 (fine) à 900 (très grasse), 400 = normale, 700 = grasse ; la plus \
                      proche que la police propose ; défaut 400",
        default: Default::Number(400.0),
        rule: Rule::Between(100.0, 900.0),
    },
    PropSpec {
        name: "style",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "\"normal\" ou \"italic\" ; défaut normal",
        default: Default::Text("normal"),
        rule: Rule::OneOf(TEXT_STYLES),
    },
    PropSpec {
        name: "align",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "alignement des lignes entre elles : \"left\", \"center\" ou \"right\" ; défaut center",
        default: Default::Text("center"),
        rule: Rule::OneOf(TEXT_ALIGNS),
    },
    PropSpec {
        name: "line_height",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nombre, hauteur d'une ligne en multiple de la taille du texte, positive ; défaut 1.2",
        default: Default::Number(1.2),
        rule: Rule::Positive,
    },
    PropSpec {
        name: "letter_spacing",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nombre, espace ajouté entre les lettres d'un mot (pas aux espaces) en pixels de la \
                      séquence, négatif = resserré ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(-1000.0, 1000.0),
    },
    PropSpec {
        name: "reveal",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nombre de 0 à 1, part des caractères affichés depuis le début (0 = rien, 1 = tout) ; animé \
                      de 0 à 1, le texte s'écrit comme à la machine ; défaut 1",
        default: Default::Number(1.0),
        rule: Rule::Between(0.0, 1.0),
    },
    PropSpec {
        name: "outline_width",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "nombre, épaisseur du contour des lettres en pixels de la séquence, 0 = aucun ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(0.0, 200.0),
    },
    PropSpec {
        name: "outline_color",
        group: PropGroup::Generator(&[Generator::Text]),
        description: "couleur du contour des lettres ; défaut noir {r: 0, g: 0, b: 0, a: 1}",
        default: Default::Color(0.0, 0.0, 0.0, 1.0),
        rule: Rule::Any,
    },
];

/// Les valeurs de `style` d'un texte.
pub const TEXT_STYLES: &[&str] = &["normal", "italic"];
/// Les valeurs de `align` d'un texte.
pub const TEXT_ALIGNS: &[&str] = &["left", "center", "right"];

impl PropSpec {
    pub fn find(name: &str) -> Option<&'static PropSpec> {
        CLIP_PROPS.iter().find(|p| p.name == name)
    }

    /// Bornes d'un nombre, s'il en a (pour un curseur) ; `Positive` donne (0, ∞) exclu à gauche.
    pub fn range(&self) -> Option<(f64, f64)> {
        match self.rule {
            Rule::Between(lo, hi) => Some((lo, hi)),
            Rule::Positive => Some((0.0, f64::INFINITY)),
            _ => None,
        }
    }

    /// Les valeurs permises d'un texte à choix (`blend_mode`), vide sinon.
    pub fn choices(&self) -> &'static [&'static str] {
        match self.rule {
            Rule::OneOf(list) => list,
            _ => &[],
        }
    }

    /// Peut-on lui poser des images clés ? (nombres, points, couleurs)
    pub fn animatable(&self) -> bool {
        !matches!(self.default, Default::Text(_))
    }

    pub fn default_value(&self) -> Value {
        self.default.value()
    }

    /// La propriété va-t-elle à un clip de cette source posé sur ce type de piste ?
    pub fn applies(&self, kind: TrackKind, source: Source) -> bool {
        match self.group {
            PropGroup::Visual => kind == TrackKind::Video,
            PropGroup::Audio => kind == TrackKind::Audio,
            PropGroup::Generator(list) => matches!(source, Source::Generator(g) if list.contains(&g)),
            // Une image fixe passe ici : la commande la refuse (le média dit s'il défile).
            PropGroup::Timed => !matches!(source, Source::Generator(_)),
        }
    }

    fn check(&self, value: &Value) -> Result<(), String> {
        self.rule.check(self.name, self.default, value)
    }
}

/// Une propriété de masque : comme `PropSpec`, pour les formes données.
#[derive(Debug)]
pub struct MaskPropSpec {
    pub name: &'static str,
    /// Les formes qui l'ont.
    pub shapes: &'static [MaskShape],
    pub description: &'static str,
    default: Default,
    rule: Rule,
}

const ALL_SHAPES: &[MaskShape] = &[MaskShape::Rectangle, MaskShape::Ellipse, MaskShape::Path];
const BOXES: &[MaskShape] = &[MaskShape::Rectangle, MaskShape::Ellipse];

/// Les propriétés d'un masque. Toutes s'animent ; les longueurs sont en pixels du calque.
pub static MASK_PROPS: &[MaskPropSpec] = &[
    MaskPropSpec {
        name: "center",
        shapes: BOXES,
        description: "point, centre du rectangle ou de l'ellipse depuis le centre du calque ; défaut {x: 0, y: 0}",
        default: Default::Point(0.0, 0.0),
        rule: Rule::Any,
    },
    MaskPropSpec {
        name: "size",
        shapes: BOXES,
        description: "point, largeur (x) et hauteur (y) du rectangle ou de l'ellipse ; défaut {x: 400, y: 300}",
        default: Default::Point(400.0, 300.0),
        rule: Rule::Any,
    },
    MaskPropSpec {
        name: "roundness",
        shapes: &[MaskShape::Rectangle],
        description: "nombre, rayon des coins arrondis du rectangle ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(0.0, 100_000.0),
    },
    MaskPropSpec {
        name: "path",
        shapes: &[MaskShape::Path],
        description: "tracé fermé, au moins trois sommets [{x, y, in: {x, y}, out: {x, y}}, …] ; `in` et `out` \
                      sont les poignées de Bézier, relatives au sommet (absentes : un coin) ; animé, chaque clé a \
                      le même nombre de sommets ; défaut un carré de 200",
        default: Default::Square,
        rule: Rule::Path,
    },
    MaskPropSpec {
        name: "feather",
        shapes: ALL_SHAPES,
        description: "nombre, largeur du bord adouci (contour progressif), à cheval sur le bord ; 0 = net ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(0.0, 10_000.0),
    },
    MaskPropSpec {
        name: "expansion",
        shapes: ALL_SHAPES,
        description: "nombre, agrandit (positif) ou rétrécit (négatif) la zone d'autant de pixels ; défaut 0",
        default: Default::Number(0.0),
        rule: Rule::Between(-10_000.0, 10_000.0),
    },
    MaskPropSpec {
        name: "opacity",
        shapes: ALL_SHAPES,
        description: "nombre de 0 à 1, force du masque ; défaut 1",
        default: Default::Number(1.0),
        rule: Rule::Between(0.0, 1.0),
    },
];

impl MaskPropSpec {
    pub fn find(name: &str) -> Option<&'static MaskPropSpec> {
        MASK_PROPS.iter().find(|p| p.name == name)
    }

    pub fn default_value(&self) -> Value {
        self.default.value()
    }

    pub fn range(&self) -> Option<(f64, f64)> {
        match self.rule {
            Rule::Between(lo, hi) => Some((lo, hi)),
            _ => None,
        }
    }

    pub fn applies(&self, shape: MaskShape) -> bool {
        self.shapes.contains(&shape)
    }
}

/// Vérifie qu'une valeur convient à la propriété `name` d'un masque de cette forme.
pub(crate) fn check_mask_prop(name: &str, shape: MaskShape, value: &Value) -> Result<(), String> {
    let usable = || {
        let names: Vec<_> = MASK_PROPS.iter().filter(|p| p.applies(shape)).map(|p| p.name).collect();
        names.join(", ")
    };
    match MaskPropSpec::find(name) {
        Some(spec) if spec.applies(shape) => spec.rule.check(name, spec.default, value),
        Some(_) => Err(format!("la propriété `{name}` ne va pas sur ce masque ; pour cette forme : {}", usable())),
        None => Err(format!("propriété de masque `{name}` inconnue ; pour cette forme : {}", usable())),
    }
}

impl Mask {
    /// Valeur d'une propriété à l'instant `t` (relatif au début du clip),
    /// stockée ou par défaut ; `None` si le nom est inconnu.
    pub fn prop(&self, name: &str, t: Time) -> Option<Value> {
        match self.props.get(name) {
            Some(param) => Some(param.sample(t)),
            None => MaskPropSpec::find(name).map(MaskPropSpec::default_value),
        }
    }
}

/// Vérifie qu'une valeur convient à la propriété `name` d'un clip de cette
/// source posé sur ce type de piste.
pub(crate) fn check_prop(name: &str, kind: TrackKind, source: Source, value: &Value) -> Result<(), String> {
    let usable = || {
        let names: Vec<_> = CLIP_PROPS.iter().filter(|p| p.applies(kind, source)).map(|p| p.name).collect();
        names.join(", ")
    };
    let Some(spec) = PropSpec::find(name) else {
        return Err(format!("propriété de clip `{name}` inconnue ; pour ce clip : {}", usable()));
    };
    if !spec.applies(kind, source) {
        return Err(format!("la propriété `{name}` ne va pas sur ce clip ; pour ce clip : {}", usable()));
    }
    spec.check(value)
}

impl Clip {
    /// Valeur d'une propriété à l'instant `t` (relatif au début du clip) :
    /// celle stockée, sinon la valeur par défaut. `None` si le nom est inconnu.
    pub fn prop(&self, name: &str, t: Time) -> Option<Value> {
        match self.props.get(name) {
            Some(param) => Some(param.sample(t)),
            None => PropSpec::find(name).map(PropSpec::default_value),
        }
    }
}
