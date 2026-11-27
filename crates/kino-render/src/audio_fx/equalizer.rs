//! Égaliseur trois bandes : grave (plateau), médium (cloche), aigu (plateau).
//! Filtres biquadratiques du « cookbook » de Robert Bristow-Johnson.

use super::{blocks, frames, number, AudioEffect, Params, Span};
use crate::effects::EffectParam;
use crate::mix::MIX_CHANNELS;
use kino_core::Time;
use std::f64::consts::PI;

pub(crate) struct Equalizer;

#[derive(Clone, Copy)]
enum Band {
    LowShelf,
    Peak,
    HighShelf,
}

/// Coefficients normalisés (b0, b1, b2, a1, a2).
fn coefficients(band: Band, freq: f64, gain_db: f64, q: f64, rate: f64) -> [f64; 5] {
    let a = 10f64.powf(gain_db / 40.0);
    let w = 2.0 * PI * freq.min(rate * 0.45) / rate;
    let (sin, cos) = w.sin_cos();
    let [b0, b1, b2, a0, a1, a2] = match band {
        Band::Peak => {
            let alpha = sin / (2.0 * q);
            [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a]
        }
        Band::LowShelf | Band::HighShelf => {
            // Pente S = 1.
            let k = 2.0 * a.sqrt() * sin / 2.0 * std::f64::consts::SQRT_2;
            let sign = if matches!(band, Band::LowShelf) { 1.0 } else { -1.0 };
            let (p, m) = (a + 1.0, a - 1.0);
            [
                a * (p - sign * m * cos + k),
                sign * 2.0 * a * (m - sign * p * cos),
                a * (p - sign * m * cos - k),
                p + sign * m * cos + k,
                -sign * 2.0 * (m + sign * p * cos),
                p + sign * m * cos - k,
            ]
        }
    };
    [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
}

/// Mémoire d'un filtre pour un canal (forme directe I).
#[derive(Clone, Copy, Default)]
struct State {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl State {
    fn run(&mut self, c: &[f64; 5], x: f64) -> f64 {
        let y = c[0] * x + c[1] * self.x1 + c[2] * self.x2 - c[3] * self.y1 - c[4] * self.y2;
        (self.x2, self.x1, self.y2, self.y1) = (self.x1, x, self.y1, y);
        y
    }
}

impl AudioEffect for Equalizer {
    fn name(&self) -> &'static str {
        "equalizer"
    }
    fn label(&self) -> &'static str {
        "Égaliseur"
    }
    fn description(&self) -> &'static str {
        "Trois bandes : graves et aigus en plateau, médiums en cloche ; gains en décibels, fréquences en hertz."
    }
    fn params(&self) -> Vec<EffectParam> {
        vec![
            number("low_gain", 0.0, -24.0, 24.0, "décibels des graves, sous `low_freq`"),
            number("low_freq", 200.0, 20.0, 2000.0, "hertz : limite des graves"),
            number("mid_gain", 0.0, -24.0, 24.0, "décibels des médiums, autour de `mid_freq`"),
            number("mid_freq", 1000.0, 100.0, 10000.0, "hertz : centre des médiums"),
            number("mid_q", 1.0, 0.1, 10.0, "largeur des médiums : petit = large, grand = étroit"),
            number("high_gain", 0.0, -24.0, 24.0, "décibels des aigus, au-dessus de `high_freq`"),
            number("high_freq", 5000.0, 1000.0, 20000.0, "hertz : limite des aigus"),
        ]
    }
    fn context(&self, _p: &Params, rate: u32) -> (usize, usize) {
        // Un plateau à 20 Hz s'éteint en une dizaine de millisecondes : 100 ms suffisent largement.
        (rate as usize / 10, 0)
    }
    fn process(&self, p: &Params, span: &Span, buf: &mut [f32]) {
        let rate = span.rate as f64;
        let bands = |t: Time| -> Vec<[f64; 5]> {
            let mut out = Vec::new();
            let mut band = |kind, gain: &str, freq: &str, q: f64| {
                let g = p.number(gain, t);
                if g != 0.0 {
                    out.push(coefficients(kind, p.number(freq, t), g, q, rate));
                }
            };
            band(Band::LowShelf, "low_gain", "low_freq", 0.0);
            band(Band::Peak, "mid_gain", "mid_freq", p.number("mid_q", t));
            band(Band::HighShelf, "high_gain", "high_freq", 0.0);
            out
        };
        let animated = p.animated();
        let mut coeffs = bands(span.local(0));
        if coeffs.is_empty() && !animated {
            return;
        }
        let mut states = [[State::default(); MIX_CHANNELS]; 3];
        blocks(span, frames(buf), if animated { 64 } else { usize::MAX }, |a, b, t| {
            if animated {
                coeffs = bands(t);
            }
            for frame in buf[a * MIX_CHANNELS..b * MIX_CHANNELS].chunks_mut(MIX_CHANNELS) {
                for (c, s) in frame.iter_mut().enumerate() {
                    let mut x = *s as f64;
                    for (k, coef) in coeffs.iter().enumerate() {
                        x = states[k][c].run(coef, x);
                    }
                    *s = x as f32;
                }
            }
        });
    }
}
