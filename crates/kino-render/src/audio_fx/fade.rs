//! Fondus : le son monte au début du clip et descend à sa fin.

use super::{choice, frames, number, AudioEffect, Params, Span};
use crate::effects::EffectParam;
use crate::mix::MIX_CHANNELS;
use kino_core::Time;
use std::f64::consts::{FRAC_PI_2, PI};

pub(crate) struct Fade;

/// Gain d'un fondu avancé de `x` (de 0, silence, à 1, plein).
fn curve(kind: &str, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    match kind {
        "smooth" => 0.5 - 0.5 * (PI * x).cos(),
        "equal_power" => (FRAC_PI_2 * x).sin(),
        _ => x,
    }
}

impl AudioEffect for Fade {
    fn name(&self) -> &'static str {
        "fade"
    }
    fn label(&self) -> &'static str {
        "Fondus"
    }
    fn description(&self) -> &'static str {
        "Fait monter le son au début du clip et descendre à sa fin (durées en secondes, depuis les bords du clip)."
    }
    fn params(&self) -> Vec<EffectParam> {
        vec![
            number("fade_in", 0.0, 0.0, 600.0, "secondes de montée depuis le début du clip (0 = aucune)"),
            number("fade_out", 0.0, 0.0, 600.0, "secondes de descente jusqu'à la fin du clip (0 = aucune)"),
            choice(
                "curve",
                "smooth",
                &["linear", "smooth", "equal_power"],
                "forme : linear (droite), smooth (douce aux deux bouts), equal_power (rapide puis douce)",
            ),
        ]
    }
    fn process(&self, p: &Params, span: &Span, buf: &mut [f32]) {
        let rate = span.rate as f64;
        let n_in = p.number("fade_in", Time::ZERO) * rate;
        let n_out = p.number("fade_out", Time::ZERO) * rate;
        if n_in <= 0.0 && n_out <= 0.0 {
            return;
        }
        let kind = p.choice("curve");
        for i in 0..frames(buf) {
            let m = span.first + i as i64;
            let mut g = 1.0;
            if n_in > 0.0 {
                g *= curve(&kind, (m - span.clip_start) as f64 / n_in);
            }
            if n_out > 0.0 {
                g *= curve(&kind, (span.clip_end - 1 - m) as f64 / n_out);
            }
            if g < 1.0 {
                for s in &mut buf[i * MIX_CHANNELS..(i + 1) * MIX_CHANNELS] {
                    *s *= g as f32;
                }
            }
        }
    }
}
