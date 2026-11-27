//! Valeurs typées des paramètres et leur animation par images clés.
//!
//! Le cœur ne sait pas ce qu'un paramètre veut dire (c'est le manifeste de
//! l'effet qui le dira au moteur de rendu) : il stocke, valide et interpole.

use crate::time::Time;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Un point 2D. L'unité (pixels, fraction de l'image) dépend du paramètre.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// Une couleur telle qu'on la choisit dans un sélecteur : composantes sRGB
/// de 0 à 1 (plus de 1 = plus lumineux que le blanc), alpha non prémultiplié.
/// La conversion en lumière linéaire est l'affaire du moteur de rendu.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    #[serde(default = "opaque")]
    pub a: f64,
}

fn opaque() -> f64 {
    1.0
}

/// Un sommet d'un tracé de Bézier fermé : sa position, et ses deux poignées
/// relatives à lui (`in` vers le sommet d'avant, `out` vers le suivant).
/// Deux poignées nulles (par défaut) font un coin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathPoint {
    pub x: f64,
    pub y: f64,
    #[serde(rename = "in", default = "origin")]
    pub handle_in: Point,
    #[serde(rename = "out", default = "origin")]
    pub handle_out: Point,
}

fn origin() -> Point {
    Point { x: 0.0, y: 0.0 }
}

impl PathPoint {
    /// Un coin, sans poignées.
    pub fn corner(x: f64, y: f64) -> PathPoint {
        PathPoint { x, y, handle_in: origin(), handle_out: origin() }
    }
}

/// La valeur d'un paramètre. En JSON : `3.5`, `true`, `"texte"`,
/// `{"x": 1, "y": 2}`, `{"r": 1, "g": 0.5, "b": 0, "a": 1}`, ou un tracé :
/// une liste de sommets `[{"x": 0, "y": 0, "in": {"x": -10, "y": 0}, "out": {"x": 10, "y": 0}}, …]`.
/// Un « choix dans une liste » est un texte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, try_from = "RawValue")]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    Point(Point),
    Color(Color),
    Path(Vec<PathPoint>),
}

/// Ce qu'on accepte à la lecture. Un point ou une couleur doit être un objet
/// avec exactement les bons champs : un tableau `[1, 2]` n'est pas deviné.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawValue {
    Bool(bool),
    Number(f64),
    Text(String),
    Fields(BTreeMap<String, f64>),
    Path(Vec<PathPoint>),
}

impl TryFrom<RawValue> for Value {
    type Error = String;

    fn try_from(raw: RawValue) -> Result<Value, String> {
        let fields = match raw {
            RawValue::Bool(b) => return Ok(Value::Bool(b)),
            RawValue::Number(n) => return Ok(Value::Number(n)),
            RawValue::Text(t) => return Ok(Value::Text(t)),
            RawValue::Path(points) => return Ok(Value::Path(points)),
            RawValue::Fields(fields) => fields,
        };
        let names: Vec<&str> = fields.keys().map(String::as_str).collect();
        match names[..] {
            ["x", "y"] => Ok(Value::Point(Point { x: fields["x"], y: fields["y"] })),
            ["b", "g", "r"] => Ok(Value::Color(Color { r: fields["r"], g: fields["g"], b: fields["b"], a: 1.0 })),
            ["a", "b", "g", "r"] => {
                Ok(Value::Color(Color { r: fields["r"], g: fields["g"], b: fields["b"], a: fields["a"] }))
            }
            _ => Err("valeur non reconnue : attendu un nombre, un booléen, un texte, un point {x, y} \
                      ou une couleur {r, g, b, a}"
                .into()),
        }
    }
}

impl Value {
    /// Nom du type, pour les messages d'erreur.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Bool(_) => "booléen",
            Value::Number(_) => "nombre",
            Value::Text(_) => "texte",
            Value::Point(_) => "point",
            Value::Color(_) => "couleur",
            Value::Path(_) => "tracé",
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// Seuls les types numériques s'interpolent, donc s'animent.
    pub fn can_animate(&self) -> bool {
        matches!(self, Value::Number(_) | Value::Point(_) | Value::Color(_) | Value::Path(_))
    }

    fn same_type(&self, other: &Value) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Refuse les nombres infinis ou indéfinis et les couleurs impossibles.
    pub(crate) fn check(&self) -> Result<(), String> {
        let finite = |parts: &[f64]| parts.iter().all(|p| p.is_finite());
        let ok = match self {
            Value::Bool(_) | Value::Text(_) => true,
            Value::Number(n) => n.is_finite(),
            Value::Point(p) => finite(&[p.x, p.y]),
            Value::Path(points) => {
                points.iter().all(|p| finite(&[p.x, p.y, p.handle_in.x, p.handle_in.y, p.handle_out.x, p.handle_out.y]))
            }
            Value::Color(c) => {
                if !finite(&[c.r, c.g, c.b, c.a]) {
                    false
                } else if c.r < 0.0 || c.g < 0.0 || c.b < 0.0 {
                    return Err("les composantes d'une couleur ne peuvent pas être négatives".into());
                } else if !(0.0..=1.0).contains(&c.a) {
                    return Err("l'alpha d'une couleur doit être entre 0 et 1".into());
                } else {
                    true
                }
            }
        };
        if ok {
            Ok(())
        } else {
            Err("valeur de paramètre invalide (nombre infini ou indéfini)".into())
        }
    }

    /// Mélange composante par composante ; `x` = 0 donne `self`, 1 donne `to`.
    /// Deux valeurs qui ne s'interpolent pas : on garde `self`.
    pub(crate) fn lerp(&self, to: &Value, x: f64) -> Value {
        let mix = |a: f64, b: f64| a + (b - a) * x;
        match (self, to) {
            (Value::Number(a), Value::Number(b)) => Value::Number(mix(*a, *b)),
            (Value::Point(a), Value::Point(b)) => Value::Point(Point { x: mix(a.x, b.x), y: mix(a.y, b.y) }),
            (Value::Color(a), Value::Color(b)) => {
                Value::Color(Color { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) })
            }
            // Sommet par sommet, poignées comprises ; deux tracés de tailles différentes ne se mélangent pas.
            (Value::Path(a), Value::Path(b)) if a.len() == b.len() => {
                let point = |p: Point, q: Point| Point { x: mix(p.x, q.x), y: mix(p.y, q.y) };
                Value::Path(
                    a.iter()
                        .zip(b)
                        .map(|(p, q)| PathPoint {
                            x: mix(p.x, q.x),
                            y: mix(p.y, q.y),
                            handle_in: point(p.handle_in, q.handle_in),
                            handle_out: point(p.handle_out, q.handle_out),
                        })
                        .collect(),
                )
            }
            _ => self.clone(),
        }
    }
}

/// Comment on passe d'une image clé à la suivante.
/// En JSON : `"hold"`, `"linear"`, `"smooth"`, `"ease_in"`, `"ease_out"`,
/// `"ease_in_out"`, `"back_out"` ou `{"bezier": [x1, y1, x2, y2]}`.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interp {
    /// La valeur reste celle de la clé jusqu'à la suivante.
    Hold,
    #[default]
    Linear,
    /// Départ et arrivée en douceur.
    Smooth,
    /// Démarre doucement et arrive vite (`cubic-bezier(0.42, 0, 1, 1)`).
    EaseIn,
    /// Démarre vite et arrive doucement (`cubic-bezier(0, 0, 0.58, 1)`) : une entrée qui se pose.
    EaseOut,
    /// Doucement aux deux bouts (`cubic-bezier(0.42, 0, 0.58, 1)`).
    EaseInOut,
    /// Dépasse un peu l'arrivée puis y revient (`cubic-bezier(0.34, 1.56, 0.64, 1)`) : une apparition qui rebondit.
    BackOut,
    /// Courbe de Bézier cubique, comme `cubic-bezier(x1, y1, x2, y2)` en CSS :
    /// temps et valeur ramenés à 0..1 entre les deux clés, de (0, 0) à (1, 1),
    /// avec les deux poignées (x1, y1) et (x2, y2).
    Bezier([f64; 4]),
}

impl Interp {
    pub(crate) fn check(&self) -> Result<(), String> {
        if let Interp::Bezier([x1, y1, x2, y2]) = self {
            if ![x1, y1, x2, y2].iter().all(|v| v.is_finite()) {
                return Err("courbe de Bézier invalide (nombre infini ou indéfini)".into());
            }
            // Hors de 0..1 en abscisse, la courbe reviendrait en arrière dans le temps.
            if !(0.0..=1.0).contains(x1) || !(0.0..=1.0).contains(x2) {
                return Err("courbe de Bézier : x1 et x2 doivent être entre 0 et 1".into());
            }
        }
        Ok(())
    }

    /// Les poignées de la courbe de Bézier qui donne exactement cette
    /// transition (pour les tirer dans l'éditeur de courbes) ; `None` pour
    /// `Hold`, qui saute. Linéaire et douce ont leurs poignées à 1/3 et 2/3
    /// du temps : x(s) = s, et la valeur suit alors s, ou 3s² − 2s³.
    pub fn bezier(&self) -> Option<[f64; 4]> {
        match *self {
            Interp::Hold => None,
            Interp::Linear => Some([1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0]),
            Interp::Smooth => Some([1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0]),
            Interp::EaseIn => Some([0.42, 0.0, 1.0, 1.0]),
            Interp::EaseOut => Some([0.0, 0.0, 0.58, 1.0]),
            Interp::EaseInOut => Some([0.42, 0.0, 0.58, 1.0]),
            Interp::BackOut => Some([0.34, 1.56, 0.64, 1.0]),
            Interp::Bezier(b) => Some(b),
        }
    }

    /// Avancement de la valeur (0 = clé de départ, 1 = clé d'arrivée) quand
    /// le temps est à la fraction `x` du chemin entre les deux clés.
    pub(crate) fn ease(&self, x: f64) -> f64 {
        match *self {
            Interp::Hold => 0.0,
            Interp::Linear => x,
            Interp::Smooth => x * x * (3.0 - 2.0 * x),
            Interp::EaseIn | Interp::EaseOut | Interp::EaseInOut | Interp::BackOut => {
                Interp::Bezier(self.bezier().unwrap_or_default()).ease(x)
            }
            Interp::Bezier([x1, y1, x2, y2]) => {
                // Coordonnée d'une cubique de 0 à 1 dont les poignées valent p1 et p2.
                let cubic = |p1: f64, p2: f64, s: f64| {
                    let u = 1.0 - s;
                    3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s
                };
                // x(s) est croissante (x1 et x2 dans 0..1) : on cherche s par
                // dichotomie. 50 tours épuisent la précision d'un f64.
                let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
                for _ in 0..50 {
                    let mid = (lo + hi) / 2.0;
                    if cubic(x1, x2, mid) < x {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                cubic(y1, y2, (lo + hi) / 2.0)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Relatif au début du clip.
    pub time: Time,
    pub value: Value,
    /// Transition vers la clé suivante (linéaire si absente).
    #[serde(default)]
    pub interp: Interp,
}

/// Un paramètre est soit fixe, soit animé par des images clés (triées par
/// instant, toutes du même type).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Param {
    Static(Value),
    Animated(Vec<Keyframe>),
}

impl Param {
    /// Valeur du paramètre à l'instant `t` (relatif au début du clip).
    pub fn sample(&self, t: Time) -> Value {
        let keys = match self {
            Param::Static(v) => return v.clone(),
            Param::Animated(keys) => keys,
        };
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return Value::Number(0.0);
        };
        if t <= first.time {
            return first.value.clone();
        }
        if t >= last.time {
            return last.value.clone();
        }
        let i = keys.partition_point(|k| k.time <= t);
        let (a, b) = (&keys[i - 1], &keys[i]);
        let x = (t - a.time).0 as f64 / (b.time - a.time).0 as f64;
        a.value.lerp(&b.value, a.interp.ease(x))
    }

    /// Pose une image clé, en remplaçant celle qui serait au même instant.
    /// Un paramètre fixe devient animé. Refuse de mélanger les types.
    pub(crate) fn set_key(&mut self, name: &str, key: Keyframe) -> Result<(), String> {
        if !key.value.can_animate() {
            return Err(format!(
                "un {} ne s'anime pas : seuls un nombre, un point, une couleur ou un tracé acceptent des images clés",
                key.value.type_name()
            ));
        }
        match self {
            Param::Animated(keys) => {
                if let Some(other) = keys.iter().find(|k| k.time != key.time && !k.value.same_type(&key.value)) {
                    return Err(format!(
                        "le paramètre `{name}` est animé avec des valeurs de type {} : une clé de type {} est refusée",
                        other.value.type_name(),
                        key.value.type_name()
                    ));
                }
                // Un tracé s'anime sommet par sommet : toutes ses clés en ont autant.
                if let Value::Path(points) = &key.value {
                    let other = keys.iter().find_map(|k| match &k.value {
                        Value::Path(p) if k.time != key.time && p.len() != points.len() => Some(p.len()),
                        _ => None,
                    });
                    if let Some(n) = other {
                        return Err(format!(
                            "le tracé `{name}` est animé avec {n} sommets : une clé de {} sommets est refusée                              (même nombre de sommets à chaque clé)",
                            points.len()
                        ));
                    }
                }
                keys.retain(|k| k.time != key.time);
                let at = keys.partition_point(|k| k.time < key.time);
                keys.insert(at, key);
            }
            Param::Static(_) => *self = Param::Animated(vec![key]),
        }
        Ok(())
    }
}
