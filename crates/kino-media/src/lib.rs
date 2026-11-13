//! Accès aux médias : informations d'un fichier, image à un instant donné, son.
//!
//! On pilote `ffmpeg` et `ffprobe` en sous-processus plutôt que de lier les
//! bibliothèques FFmpeg : rien à compiler sous Windows, et un fichier qui fait
//! planter le décodeur ne fait pas planter Kino. Le coût (≈ 50 ms par appel)
//! est acceptable pour afficher une image ; la lecture continue (jalon 4)
//! passera par un processus qui reste ouvert.

mod audio;
mod cache;
mod frame;
mod probe;
mod tool;

pub use audio::{audio, AudioBuffer};
pub use cache::{CacheStats, FrameCache};
pub use frame::{frame_at, Frame};
pub use probe::{probe, ColorInfo, ColorMatrix, MediaInfo};
pub use tool::{ffmpeg, ffprobe, MediaError};
