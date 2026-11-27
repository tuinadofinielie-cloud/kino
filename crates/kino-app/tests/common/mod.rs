//! Médias de test, fabriqués par ffmpeg au premier usage, et la carte partagée.
#![allow(dead_code)] // chaque fichier de test n'en utilise qu'une partie

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, OnceLock};

pub struct Fixtures {
    /// H.264 160×90, 2 s à 25 i/s, couleur unie (48, 128, 208), sans son.
    pub video: PathBuf,
    /// PNG 40×60 (portrait), couleur unie (200, 60, 40).
    pub still: PathBuf,
    /// WAV 1 s, sinus à 440 Hz.
    pub tone: PathBuf,
    /// Un texte déguisé en vidéo.
    pub fake: PathBuf,
    /// Une prise : mire animée 160×90, 6 s à 25 i/s, avec un son.
    pub rush: PathBuf,
    /// WAV mono 2 s : silence pendant 0,5 s, puis sinus d'amplitude 0,8.
    pub voice: PathBuf,
}

pub fn fixtures() -> &'static Fixtures {
    static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
    FIXTURES.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-app-bibliotheque");
        std::fs::create_dir_all(&dir).unwrap();
        let f = Fixtures {
            video: dir.join("plan.mp4"),
            still: dir.join("photo.png"),
            tone: dir.join("son.wav"),
            fake: dir.join("faux.mp4"),
            rush: dir.join("prise.mp4"),
            voice: dir.join("voix.wav"),
        };
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=0x3080D0:s=160x90:r=25:d=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv444p",
                "-crf",
                "0",
            ],
            &f.video,
        );
        ffmpeg(&["-f", "lavfi", "-i", "color=c=0xC83C28:s=40x60", "-frames:v", "1"], &f.still);
        ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=440:duration=1"], &f.tone);
        std::fs::write(&f.fake, "pas une vidéo").unwrap();
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x90:r=25:d=6",
                "-f",
                "lavfi",
                "-i",
                "aevalsrc='0.6*sin(2*PI*220*t)*abs(sin(PI*t/2))':s=48000:d=6",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ],
            &f.rush,
        );
        ffmpeg(&["-f", "lavfi", "-i", "aevalsrc='if(lt(t,0.5),0,0.8*sin(2*PI*440*t))':s=48000:d=2"], &f.voice);
        f
    })
}

fn ffmpeg(args: &[&str], out: &Path) {
    if out.exists() {
        return;
    }
    let status = Process::new("ffmpeg").args(["-y", "-loglevel", "error"]).args(args).arg(out).status();
    assert!(status.is_ok_and(|s| s.success()), "ffmpeg n'a pas produit {}", out.display());
}

/// Un dossier vide propre à chaque test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("kino-app-essais").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn shown(path: &Path) -> String {
    std::path::absolute(path).unwrap().to_string_lossy().into_owned()
}

pub fn gpu() -> Arc<kino_render::Gpu> {
    static GPU: OnceLock<Arc<kino_render::Gpu>> = OnceLock::new();
    Arc::clone(GPU.get_or_init(|| Arc::new(kino_render::Gpu::new().expect("le rendu a besoin d'une carte graphique"))))
}

/// Où ranger les captures de l'interface. Les vignettes viennent de ffmpeg, qui
/// ne décode pas au pixel près d'une version à l'autre (9.0 sous Windows, 6.1
/// sous Ubuntu 24.04, comme l'intégration continue) : une capture par système.
pub fn snapshot_options() -> egui_kittest::SnapshotOptions {
    let dir = if cfg!(windows) { "snapshots" } else { "snapshots/linux" };
    egui_kittest::SnapshotOptions::new().output_path(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(dir))
}
