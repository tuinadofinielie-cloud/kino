//! Compresseur : au-dessus du seuil, le niveau monte `ratio` fois moins vite.
//! Détection de crête sur les deux canaux à la fois (l'image stéréo ne bouge
//! pas), lissée par l'attaque et le relâchement, en décibels.

use super::{blocks, db, frames, number, AudioEffect, Params, Span};
use crate::effects::EffectParam;
use crate::mix::MIX_CHANNELS;

pub(crate) struct Compressor;

impl AudioEffect for Compressor {
    fn name(&self) -> &'static str {
        "compressor"
    }
    fn label(&self) -> &'static str {
        "Compresseur"
    }
    fn description(&self) -> &'static str {
        "Resserre les écarts de niveau : au-dessus du seuil, le son monte `ratio` fois moins ; `makeup` remonte le tout."
    }
    fn params(&self) -> Vec<EffectParam> {
        vec![
            number("threshold", -20.0, -60.0, 0.0, "décibels (0 = plein niveau) à partir desquels le son est réduit"),
            number(
                "ratio",
                4.0,
                1.0,
                20.0,
                "réduction au-dessus du seuil : 4 = 4 dB de plus en entrée pour 1 dB en sortie",
            ),
            number("attack", 10.0, 0.1, 500.0, "millisecondes pour réduire quand le son dépasse le seuil"),
            number("release", 150.0, 1.0, 2000.0, "millisecondes pour revenir quand il repasse dessous"),
            number("makeup", 0.0, 0.0, 24.0, "décibels ajoutés après la réduction"),
        ]
    }
    fn context(&self, p: &Params, rate: u32) -> (usize, usize) {
        // La mémoire du lissage s'éteint à e⁻⁵ (moins de 1 %) après cinq constantes de temps.
        let ms = p.max_number("attack") + p.max_number("release");
        ((5.0 * ms / 1000.0 * rate as f64).ceil() as usize, 0)
    }
    fn process(&self, p: &Params, span: &Span, buf: &mut [f32]) {
        let rate = span.rate as f64;
        let coef = |ms: f64| (-1.0 / (ms / 1000.0 * rate)).exp();
        // Réduction en cours, en décibels (0 au départ : le silence d'avant le clip).
        let mut env = 0.0f64;
        blocks(span, frames(buf), 64, |a, b, t| {
            let (threshold, ratio) = (p.number("threshold", t), p.number("ratio", t));
            let (attack, release) = (coef(p.number("attack", t)), coef(p.number("release", t)));
            let makeup = p.number("makeup", t);
            let slope = 1.0 - 1.0 / ratio;
            for frame in buf[a * MIX_CHANNELS..b * MIX_CHANNELS].chunks_mut(MIX_CHANNELS) {
                let peak = frame.iter().fold(0f32, |m, s| m.max(s.abs())) as f64;
                let level = 20.0 * peak.max(1e-9).log10();
                let target = (level - threshold).max(0.0) * slope;
                let k = if target > env { attack } else { release };
                env = target + k * (env - target);
                let g = db(makeup - env) as f32;
                for s in frame {
                    *s *= g;
                }
            }
        });
    }
}
