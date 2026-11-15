//! Extraire le son d'un média.

use crate::probe::MediaInfo;
use crate::tool::{self, MediaError, Res};
use kino_core::{Time, TICKS_PER_SECOND};
use std::ffi::OsString;
use std::path::Path;

/// Échantillons flottants (−1 à 1), entrelacés : pour du stéréo,
/// gauche, droite, gauche, droite...
#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl AudioBuffer {
    /// Nombre d'instants d'échantillonnage (un par canal à chaque fois).
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels as usize
    }

    pub fn duration(&self) -> Time {
        Time(self.frames() as i64 * TICKS_PER_SECOND / self.sample_rate as i64)
    }
}

/// Le son de `path` de `start` à `start + duration` (positions dans le
/// média), rééchantillonné en `sample_rate` Hz sur `channels` canaux.
/// `info` vient de [`crate::probe`].
///
/// Le tampon a toujours exactement la longueur demandée : au-delà de la fin
/// du média, c'est du silence. Le mixage de la timeline peut ainsi compter
/// sur des tailles fixes.
///
/// Une source mono est copiée à plein niveau sur chaque canal, comme le font
/// les logiciels de montage : une voix enregistrée en mono ne doit pas
/// paraître plus faible une fois posée sur une timeline stéréo.
pub fn audio(
    path: &Path,
    info: &MediaInfo,
    start: Time,
    duration: Time,
    sample_rate: u32,
    channels: u16,
) -> Res<AudioBuffer> {
    let invalid = |message: String| MediaError::Invalid { path: path.into(), message };
    let Some(source_channels) = info.audio_channels else {
        return Err(invalid("ce média n'a pas de son".into()));
    };
    if start < Time::ZERO || duration <= Time::ZERO {
        return Err(invalid(format!("plage invalide ({:.3}s, {:.3}s)", start.as_secs(), duration.as_secs())));
    }
    if sample_rate == 0 || channels == 0 {
        return Err(invalid("fréquence ou nombre de canaux nul".into()));
    }
    tool::check_exists(path)?;

    let mut args = decode_args(path, start, source_channels, sample_rate, channels);
    // `-t` après `-i` : durée de la sortie, coupée à l'échantillon près.
    let at = args.len() - 1;
    args.splice(at..at, ["-t".into(), OsString::from(tool::secs_arg(duration.as_secs()))]);
    let bytes = tool::run("ffmpeg", &tool::ffmpeg(), &args, path)?;

    // Les ticks sont divisibles par 44 100 et 48 000 : la division tombe
    // juste pour les fréquences usuelles.
    let frames = (duration.0 as i128 * sample_rate as i128 / TICKS_PER_SECOND as i128) as usize;
    let mut samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    samples.resize(frames * channels as usize, 0.0);
    Ok(AudioBuffer { sample_rate, channels, samples })
}

/// Les arguments de ffmpeg pour sortir le son à partir de `start`, en
/// flottants 32 bits entrelacés, vers la sortie standard. Partagé avec
/// `AudioStream`.
pub(crate) fn decode_args(
    path: &Path,
    start: Time,
    source_channels: u16,
    sample_rate: u32,
    channels: u16,
) -> Vec<OsString> {
    // Sauter directement à `start` (-ss avant -i) peut tomber faux de plusieurs
    // millisecondes : vu 16 ms dans un MKV en PCM (horodatages arrondis à la
    // milliseconde, paquets de 21,33 ms). On saute donc grossièrement une
    // seconde avant, puis finement en décodant (-ss après -i), ce qui est juste.
    let coarse = (start.as_secs() - 1.0).max(0.0);
    let mut args: Vec<OsString> = ["-nostdin", "-v", "error"].map(OsString::from).to_vec();
    if coarse > 0.0 {
        args.extend(["-ss".into(), tool::secs_arg(coarse).into()]);
    }
    args.extend(["-i".into(), path.as_os_str().to_owned()]);
    args.extend(["-ss".into(), tool::secs_arg(start.as_secs() - coarse).into()]);
    args.extend(["-map", "0:a:0"].map(OsString::from));
    if source_channels == 1 && channels > 1 {
        // `-ac` baisserait chaque canal de 3 dB (loi de panoramique de
        // FFmpeg, non réglable pour le mono) : on duplique avec `pan`.
        let copies: String = (0..channels).map(|c| format!("|c{c}=c0")).collect();
        args.extend(["-af".into(), format!("pan={channels}c{copies}").into()]);
    } else {
        args.extend(["-ac".into(), channels.to_string().into()]);
    }
    args.extend(["-ar".into(), sample_rate.to_string().into()]);
    args.extend(["-f", "f32le", "pipe:1"].map(OsString::from));
    args
}
