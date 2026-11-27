//! Réduction de bruit simple : dans chaque bande de fréquence, ce qui reste sous
//! le seuil (le souffle) est atténué, le reste passe. Analyse par fenêtres de
//! 2 048 instants qui se chevauchent aux trois quarts (Hann), calées sur le
//! début du clip : le résultat ne dépend pas de la façon dont on découpe le son.

use super::{frames, number, AudioEffect, Params, Span};
use crate::effects::EffectParam;
use crate::mix::MIX_CHANNELS;
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use std::f64::consts::PI;

pub(crate) struct Denoise;

const N: usize = 2048;
const HOP: usize = N / 4;

impl AudioEffect for Denoise {
    fn name(&self) -> &'static str {
        "denoise"
    }
    fn label(&self) -> &'static str {
        "Réduction de bruit"
    }
    fn description(&self) -> &'static str {
        "Atténue ce qui reste sous un seuil dans chaque bande de fréquence (souffle, ronronnement léger)."
    }
    fn params(&self) -> Vec<EffectParam> {
        vec![
            number("threshold", -50.0, -100.0, 0.0, "décibels : dans une bande, ce qui est plus faible est du bruit"),
            number("reduction", 24.0, 0.0, 60.0, "décibels retirés au bruit (0 = rien)"),
        ]
    }
    fn context(&self, _p: &Params, _rate: u32) -> (usize, usize) {
        (N, N)
    }
    fn process(&self, p: &Params, span: &Span, buf: &mut [f32]) {
        let len = frames(buf);
        if len == 0 {
            return;
        }
        let mut planner = FftPlanner::<f32>::new();
        let (forward, inverse) = (planner.plan_fft_forward(N), planner.plan_fft_inverse(N));
        let window: Vec<f32> = (0..N).map(|n| (0.5 - 0.5 * (2.0 * PI * n as f64 / N as f64).cos()) as f32).collect();
        let mut out = vec![0f32; buf.len()];
        // Fenêtres qui commencent sur la grille du clip et touchent le tampon.
        let origin = span.clip_start;
        let first_k = (span.first - N as i64 + 1 - origin + HOP as i64 - 1).div_euclid(HOP as i64);
        let last_k = (span.first + len as i64 - 1 - origin).div_euclid(HOP as i64);
        let mut bins = [vec![Complex::default(); N], vec![Complex::default(); N]];
        // Une sinusoïde d'amplitude 1 donne |X| = N/4 au travers de la fenêtre.
        let scale = 4.0 / N as f32;
        for k in first_k..=last_k {
            let start = origin + k * HOP as i64 - span.first;
            let center = (start + N as i64 / 2).clamp(0, len as i64 - 1) as usize;
            let threshold = super::db(p.number("threshold", span.local(center))) as f32;
            let floor = super::db(-p.number("reduction", span.local(center))) as f32;
            for (c, bins) in bins.iter_mut().enumerate() {
                for (n, bin) in bins.iter_mut().enumerate() {
                    let i = start + n as i64;
                    let x = if (0..len as i64).contains(&i) { buf[i as usize * MIX_CHANNELS + c] } else { 0.0 };
                    *bin = Complex::new(x * window[n], 0.0);
                }
                forward.process(bins);
            }
            let [l, r] = &mut bins;
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                // Les deux canaux ensemble : l'image stéréo ne bouge pas.
                let level = a.norm().max(b.norm()) * scale;
                let g = (level / threshold).powi(2).clamp(floor, 1.0);
                *a *= g;
                *b *= g;
            }
            for (c, bins) in bins.iter_mut().enumerate() {
                inverse.process(bins);
                for (n, bin) in bins.iter().enumerate() {
                    let i = start + n as i64;
                    if (0..len as i64).contains(&i) {
                        // Fenêtre de Hann deux fois, aux trois quarts : la somme vaut 1,5.
                        out[i as usize * MIX_CHANNELS + c] += bin.re * window[n] / (N as f32 * 1.5);
                    }
                }
            }
        }
        buf.copy_from_slice(&out);
    }
}
