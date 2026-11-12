use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::{Add, Sub};

/// Nombre de ticks par seconde (le « flick »). Ce nombre est divisible par
/// 24, 25, 30, 60, 30000/1001, 44100, 48000... : une image ou un échantillon
/// audio tombe toujours sur un entier, donc aucune dérive d'arrondi.
pub const TICKS_PER_SECOND: i64 = 705_600_000;

/// Un instant ou une durée, en ticks entiers. Sérialisé en secondes (f64)
/// pour rester lisible par un humain ou un agent ; l'aller-retour est exact
/// pour toute durée réaliste (plusieurs semaines).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Time(pub i64);

impl Time {
    pub const ZERO: Time = Time(0);

    pub fn from_secs(secs: f64) -> Time {
        Time((secs * TICKS_PER_SECOND as f64).round() as i64)
    }

    pub fn as_secs(self) -> f64 {
        self.0 as f64 / TICKS_PER_SECOND as f64
    }
}

impl Add for Time {
    type Output = Time;
    fn add(self, rhs: Time) -> Time {
        Time(self.0 + rhs.0)
    }
}

impl Sub for Time {
    type Output = Time;
    fn sub(self, rhs: Time) -> Time {
        Time(self.0 - rhs.0)
    }
}

impl Serialize for Time {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(self.as_secs())
    }
}

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Time, D::Error> {
        let secs = f64::deserialize(d)?;
        if !secs.is_finite() || secs.abs() > 1.0e7 {
            return Err(serde::de::Error::custom("temps invalide (secondes attendues)"));
        }
        Ok(Time::from_secs(secs))
    }
}

/// Cadence d'images sous forme de fraction (ex. 30000/1001 pour 29,97).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    pub fn new(num: u32, den: u32) -> Fps {
        Fps { num, den }
    }

    /// Durée d'une image.
    pub fn frame(self) -> Time {
        self.frames_to_time(1)
    }

    pub fn frames_to_time(self, frames: i64) -> Time {
        let t = frames as i128 * TICKS_PER_SECOND as i128 * self.den as i128 / self.num as i128;
        Time(t as i64)
    }

    /// Aligne sur l'image la plus proche.
    pub fn snap(self, t: Time) -> Time {
        let unit = TICKS_PER_SECOND as i128 * self.den as i128;
        let scaled = t.0 as i128 * self.num as i128;
        let frames = (2 * scaled + unit).div_euclid(2 * unit);
        self.frames_to_time(frames as i64)
    }

    /// Aligne sur l'image précédente (ne dépasse jamais `t`).
    pub fn snap_down(self, t: Time) -> Time {
        let unit = TICKS_PER_SECOND as i128 * self.den as i128;
        let frames = (t.0 as i128 * self.num as i128).div_euclid(unit);
        self.frames_to_time(frames as i64)
    }
}
