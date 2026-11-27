//! Où va un point du calque d'un clip dans la séquence, et l'inverse : la même
//! transformation que le rendu (`kino-render`, `compose::to_uv`). En pixels de
//! la séquence (y vers le bas) ; le calque est mesuré depuis son centre.
//! `centre + position + ancre + R·S·(l − ancre)` : l'ancre n'est qu'un pivot.

use kino_core::{Clip, Point, Time, Value};

struct Transform {
    position: (f64, f64),
    scale: (f64, f64),
    anchor: (f64, f64),
    sin: f64,
    cos: f64,
}

fn point(value: Option<Value>, default: (f64, f64)) -> (f64, f64) {
    match value {
        Some(Value::Point(p)) => (p.x, p.y),
        _ => default,
    }
}

fn transform(clip: &Clip, local: Time) -> Transform {
    let angle = clip.prop("rotation", local).and_then(|v| v.as_number()).unwrap_or(0.0).to_radians();
    let (sin, cos) = angle.sin_cos();
    Transform {
        position: point(clip.prop("position", local), (0.0, 0.0)),
        scale: point(clip.prop("scale", local), (1.0, 1.0)),
        anchor: point(clip.prop("anchor", local), (0.0, 0.0)),
        sin,
        cos,
    }
}

/// Le point `l` du calque (depuis son centre), dans la séquence de taille `seq`,
/// à l'instant `local` du clip.
pub fn layer_to_sequence(clip: &Clip, local: Time, l: Point, seq: (f64, f64)) -> Point {
    let t = transform(clip, local);
    let (u, v) = ((l.x - t.anchor.0) * t.scale.0, (l.y - t.anchor.1) * t.scale.1);
    Point {
        x: seq.0 / 2.0 + t.position.0 + t.anchor.0 + t.cos * u - t.sin * v,
        y: seq.1 / 2.0 + t.position.1 + t.anchor.1 + t.sin * u + t.cos * v,
    }
}

/// L'inverse : le point du calque montré en `p` de la séquence. `None` si le
/// calque est écrasé à rien (échelle nulle).
pub fn sequence_to_layer(clip: &Clip, local: Time, p: Point, seq: (f64, f64)) -> Option<Point> {
    let t = transform(clip, local);
    if t.scale.0.abs() < 1e-9 || t.scale.1.abs() < 1e-9 {
        return None;
    }
    let dx = p.x - seq.0 / 2.0 - t.position.0 - t.anchor.0;
    let dy = p.y - seq.1 / 2.0 - t.position.1 - t.anchor.1;
    let (rx, ry) = (t.cos * dx + t.sin * dy, -t.sin * dx + t.cos * dy);
    Some(Point { x: t.anchor.0 + rx / t.scale.0, y: t.anchor.1 + ry / t.scale.1 })
}
