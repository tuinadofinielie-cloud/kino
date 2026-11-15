//! Médias de test, générés par ffmpeg au premier usage. On les fabrique
//! plutôt que de les stocker dans le dépôt : on connaît ainsi exactement le
//! contenu de chaque image, et le dépôt reste léger.
#![allow(dead_code)] // chaque fichier de test n'utilise qu'une partie des médias

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub const W: u32 = 64;
pub const H: u32 = 48;

pub struct Fixtures {
    /// FFV1 en RGB, sans perte : 25 i/s, 2 s (50 images), avec son.
    /// L'image n vaut partout rouge = 5n, vert = 250 − 5n, bleu = 128.
    pub lossless: PathBuf,
    /// H.264 (avec perte) : 25 i/s, 12 images, sans son.
    /// L'image n vaut rouge = 20n, vert = 240 − 20n, bleu = 128.
    pub h264: PathBuf,
    /// La vidéo H.264 marquée « tournée de 90° ».
    pub rotated: PathBuf,
    /// PNG 40×30 : rouge = 6x, vert = 8y, bleu = 200.
    pub still: PathBuf,
    /// WAV mono 44,1 kHz, 1 s, sinus à 440 Hz.
    pub tone: PathBuf,
    /// H.264 1280×720, 5 images, codé en BT.709 mais sans le dire (comme
    /// beaucoup de fichiers réels) : couleur unie (208, 64, 32).
    pub hd_untagged: PathBuf,
    /// MKV, son PCM mono 48 kHz, 20 s : silence, sauf un sinus à 1 kHz de 15 s à 15,1 s.
    /// Les horodatages du MKV sont arrondis à la milliseconde (piège pour les sauts).
    pub beep_mkv: PathBuf,
}

pub fn fixtures() -> &'static Fixtures {
    static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
    FIXTURES.get_or_init(build)
}

fn build() -> Fixtures {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-media-fixtures");
    std::fs::create_dir_all(&dir).unwrap();
    let f = Fixtures {
        lossless: dir.join("lossless.mkv"),
        h264: dir.join("h264.mp4"),
        rotated: dir.join("rotated.mp4"),
        still: dir.join("still.png"),
        tone: dir.join("tone.wav"),
        hd_untagged: dir.join("hd-untagged.mp4"),
        beep_mkv: dir.join("beep.mkv"),
    };
    let size = format!("{W}x{H}");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("color=black:s={size}:r=25:d=2,format=rgb24,geq=r='5*N':g='250-5*N':b=128"),
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "bgr0",
            "-c:a",
            "pcm_s16le",
        ],
        &f.lossless,
    );
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("color=black:s={size}:r=25,format=rgb24,geq=r='20*N':g='240-20*N':b=128"),
            "-frames:v",
            "12",
            "-c:v",
            "libx264",
            "-crf",
            "10",
            "-pix_fmt",
            "yuv420p",
        ],
        &f.h264,
    );
    ffmpeg(&["-display_rotation", "90", "-i", f.h264.to_str().unwrap(), "-c", "copy"], &f.rotated);
    ffmpeg(
        &["-f", "lavfi", "-i", "color=black:s=40x30,format=rgb24,geq=r='6*X':g='8*Y':b=200", "-frames:v", "1"],
        &f.still,
    );
    ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=1"], &f.tone);
    ffmpeg(
        &["-f", "lavfi", "-i", "aevalsrc='0.9*sin(2*PI*1000*t)*between(t,15,15.1)':s=48000:d=20", "-c:a", "pcm_s16le"],
        &f.beep_mkv,
    );
    let tagged = dir.join("hd-709.mp4");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=0xD04020:s=1280x720:r=25,format=rgb24",
            "-frames:v",
            "5",
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            "-c:v",
            "libx264",
            "-crf",
            "1",
        ],
        &tagged,
    );
    // On efface l'étiquette de couleur du flux, sans réencoder.
    let strip = "h264_metadata=matrix_coefficients=2:colour_primaries=2:transfer_characteristics=2";
    ffmpeg(&["-i", tagged.to_str().unwrap(), "-c", "copy", "-bsf:v", strip], &f.hd_untagged);
    f
}

fn ffmpeg(args: &[&str], out: &Path) {
    let program = kino_media::ffmpeg();
    let status =
        Command::new(&program).args(["-nostdin", "-v", "error", "-y"]).args(args).arg(out).status().unwrap_or_else(
            |e| {
                panic!(
                    "ffmpeg introuvable ({}) : les tests de kino-media en ont besoin. \
                 Installe FFmpeg (winget install Gyan.FFmpeg) ou indique son chemin dans KINO_FFMPEG. [{e}]",
                    program.display()
                )
            },
        );
    assert!(status.success(), "ffmpeg n'a pas pu générer {}", out.display());
}
