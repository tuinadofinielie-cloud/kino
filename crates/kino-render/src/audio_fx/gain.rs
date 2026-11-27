//! Gain : monte ou baisse le son, en décibels ; s'anime.

use super::{blocks, db, frames, number, AudioEffect, Params, Span};
use crate::effects::EffectParam;
use crate::mix::MIX_CHANNELS;

pub(crate) struct Gain;

impl AudioEffect for Gain {
    fn name(&self) -> &'static str {
        "gain"
    }
    fn label(&self) -> &'static str {
        "Gain"
    }
    fn description(&self) -> &'static str {
        "Monte ou baisse le son, en décibels (s'anime : une clé par niveau)."
    }
    fn params(&self) -> Vec<EffectParam> {
        vec![number("gain", 0.0, -60.0, 24.0, "décibels : 0 = inchangé, -6 = moitié de l'amplitude, +6 = double")]
    }
    fn process(&self, p: &Params, span: &Span, buf: &mut [f32]) {
        let step = if p.animated() { 32 } else { usize::MAX };
        blocks(span, frames(buf), step, |a, b, t| {
            let k = db(p.number("gain", t)) as f32;
            for s in &mut buf[a * MIX_CHANNELS..b * MIX_CHANNELS] {
                *s *= k;
            }
        });
    }
}
