//! Repérer les silences d'un son : niveau RMS par fenêtres de 10 ms, sous un seuil en dB pendant au moins une
//! durée minimale. On garde une marge de chaque côté, pour ne pas couper le souffle d'une phrase.
//!
//! Le son arrive par morceaux (`push`) : une séquence d'une heure n'a jamais besoin d'être entière en mémoire.

use kino_core::{Time, TimeRange, TICKS_PER_SECOND};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilenceOptions {
    /// Sous ce niveau (dB par rapport à la pleine échelle), c'est du silence. −40 dB par défaut.
    pub threshold_db: f64,
    /// Un silence plus court est gardé (une respiration entre deux mots). 0,5 s par défaut.
    pub min_duration: Time,
    /// Silence gardé de chaque côté de ce qu'on retire. 0,1 s par défaut.
    pub padding: Time,
}

impl Default for SilenceOptions {
    fn default() -> SilenceOptions {
        SilenceOptions { threshold_db: -40.0, min_duration: Time::from_secs(0.5), padding: Time::from_secs(0.1) }
    }
}

/// Fenêtres par seconde.
const WINDOWS_PER_SECOND: u32 = 100;

pub struct SilenceDetector {
    options: SilenceOptions,
    rate: u32,
    channels: usize,
    /// Taille d'une fenêtre, en instants (un échantillon par canal).
    window: usize,
    /// Somme des carrés et nombre de valeurs de la fenêtre en cours.
    sum: f64,
    count: usize,
    /// Fenêtres déjà closes.
    windows: u64,
    /// Début (en fenêtres) du silence en cours.
    quiet_since: Option<u64>,
    found: Vec<(u64, u64)>,
}

impl SilenceDetector {
    pub fn new(rate: u32, channels: usize, options: SilenceOptions) -> SilenceDetector {
        SilenceDetector {
            options,
            rate,
            channels: channels.max(1),
            window: (rate / WINDOWS_PER_SECOND).max(1) as usize,
            sum: 0.0,
            count: 0,
            windows: 0,
            quiet_since: None,
            found: Vec::new(),
        }
    }

    /// La suite du son : échantillons entrelacés, de −1 à 1.
    pub fn push(&mut self, samples: &[f32]) {
        let per_window = self.window * self.channels;
        for &x in samples {
            self.sum += (x as f64) * (x as f64);
            self.count += 1;
            if self.count == per_window {
                self.close_window();
            }
        }
    }

    fn close_window(&mut self) {
        let rms = (self.sum / self.count.max(1) as f64).sqrt();
        let db = if rms > 0.0 { 20.0 * rms.log10() } else { f64::NEG_INFINITY };
        let quiet = db < self.options.threshold_db;
        match (quiet, self.quiet_since) {
            (true, None) => self.quiet_since = Some(self.windows),
            (false, Some(since)) => {
                self.found.push((since, self.windows));
                self.quiet_since = None;
            }
            _ => {}
        }
        self.windows += 1;
        self.sum = 0.0;
        self.count = 0;
    }

    fn time_of(&self, window: u64) -> Time {
        Time((window as i128 * self.window as i128 * TICKS_PER_SECOND as i128 / self.rate as i128) as i64)
    }

    /// Les silences trouvés, en temps depuis le début du son, marges retirées. Le dernier silence va jusqu'à la
    /// fin du son poussé.
    pub fn finish(mut self) -> Vec<TimeRange> {
        if self.count > 0 {
            self.close_window();
        }
        if let Some(since) = self.quiet_since.take() {
            self.found.push((since, self.windows));
        }
        let o = self.options;
        let end_of_sound = self.time_of(self.windows);
        self.found
            .iter()
            .filter_map(|&(a, b)| {
                let (start, end) = (self.time_of(a), self.time_of(b));
                if end - start < o.min_duration {
                    return None;
                }
                // Pas de marge au tout début ni à la toute fin : rien à y protéger.
                let start = if a == 0 { start } else { start + o.padding };
                let end = if end == end_of_sound { end } else { end - o.padding };
                (start < end).then_some(TimeRange { start, end })
            })
            .collect()
    }
}

/// Les silences d'un son entier (voir [`SilenceDetector`]).
pub fn silences(samples: &[f32], rate: u32, channels: usize, options: SilenceOptions) -> Vec<TimeRange> {
    let mut d = SilenceDetector::new(rate, channels, options);
    d.push(samples);
    d.finish()
}
