//! Trouver et lancer `ffmpeg` / `ffprobe`.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Variable d'environnement donnant le chemin de `ffmpeg` (ex.
/// `C:\outils\ffmpeg\bin\ffmpeg.exe`). `ffprobe` est cherché à côté.
pub const FFMPEG_ENV: &str = "KINO_FFMPEG";

#[derive(Debug)]
pub enum MediaError {
    /// `ffmpeg` ou `ffprobe` n'a pas pu être lancé.
    ToolMissing(&'static str),
    FileNotFound(PathBuf),
    /// L'outil a tourné mais a échoué ; `message` reprend la fin de son stderr.
    ToolFailed {
        tool: &'static str,
        path: PathBuf,
        message: String,
    },
    /// Le fichier a été lu mais ne contient pas ce qu'on attend.
    Invalid {
        path: PathBuf,
        message: String,
    },
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MediaError::ToolMissing(tool) => write!(
                f,
                "{tool} introuvable : installe FFmpeg (winget install Gyan.FFmpeg) ou indique le chemin de ffmpeg dans {FFMPEG_ENV}"
            ),
            MediaError::FileNotFound(path) => write!(f, "fichier introuvable : {}", path.display()),
            MediaError::ToolFailed { tool, path, message } => {
                write!(f, "{tool} n'a pas pu lire {} : {message}", path.display())
            }
            MediaError::Invalid { path, message } => write!(f, "{} : {message}", path.display()),
        }
    }
}

impl std::error::Error for MediaError {}

pub(crate) type Res<T> = Result<T, MediaError>;

/// Chemin de `ffmpeg` : `KINO_FFMPEG` s'il est défini, sinon le PATH.
pub fn ffmpeg() -> PathBuf {
    std::env::var_os(FFMPEG_ENV).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("ffmpeg"))
}

/// Chemin de `ffprobe` : à côté de `KINO_FFMPEG` s'il est défini, sinon le PATH.
pub fn ffprobe() -> PathBuf {
    match std::env::var_os(FFMPEG_ENV) {
        Some(ffmpeg) => {
            let ffmpeg = PathBuf::from(ffmpeg);
            let name = match ffmpeg.extension() {
                Some(ext) => format!("ffprobe.{}", ext.to_string_lossy()),
                None => "ffprobe".into(),
            };
            ffmpeg.with_file_name(name)
        }
        None => PathBuf::from("ffprobe"),
    }
}

pub(crate) fn check_exists(path: &Path) -> Res<()> {
    if path.exists() {
        Ok(())
    } else {
        Err(MediaError::FileNotFound(path.to_path_buf()))
    }
}

/// Une commande `ffmpeg` sans fenêtre ni entrée standard (pour écrire dans
/// son entrée, la remplacer par un tuyau : `.stdin(Stdio::piped())`).
pub fn ffmpeg_command() -> Command {
    command(&ffmpeg())
}

/// Prépare une commande sans fenêtre ni entrée standard.
pub(crate) fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    // Le serveur MCP parle sur stdin : ffmpeg ne doit surtout pas y lire
    // (il y guette la touche « q »), sinon il volerait des messages.
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Sans CREATE_NO_WINDOW, une application graphique ferait clignoter
        // une console noire à chaque image décodée.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Lance l'outil, attend la fin, et renvoie sa sortie standard s'il a réussi.
pub(crate) fn run<I, S>(tool: &'static str, program: &Path, args: I, path: &Path) -> Res<Vec<u8>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output: Output = command(program).args(args).output().map_err(|_| MediaError::ToolMissing(tool))?;
    if !output.status.success() {
        return Err(MediaError::ToolFailed { tool, path: path.to_path_buf(), message: stderr_tail(&output.stderr) });
    }
    Ok(output.stdout)
}

/// Dernière ligne utile du stderr : c'est là que FFmpeg dit ce qui ne va pas.
pub(crate) fn stderr_tail(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("échec sans message");
    line.trim().to_string()
}

/// Temps en secondes pour la ligne de commande. Six décimales : la
/// microseconde, bien plus fin que la moitié d'une image à 240 i/s.
pub(crate) fn secs_arg(secs: f64) -> String {
    format!("{secs:.6}")
}
