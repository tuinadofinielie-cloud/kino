//! Accès aux médias : informations d'un fichier, image à un instant donné, son.
//!
//! On pilote `ffmpeg` et `ffprobe` en sous-processus plutôt que de lier les
//! bibliothèques FFmpeg : rien à compiler sous Windows, et un fichier qui fait
//! planter le décodeur ne fait pas planter Kino. Le coût (≈ 50 ms par appel)
//! est acceptable pour afficher une image ; la lecture continue passe par un
//! processus qui reste ouvert (`VideoStream`, `AudioStream`).

mod audio;
mod cache;
mod frame;
mod probe;
mod proxy;
mod stream;
mod tool;

pub use audio::{audio, AudioBuffer};
pub use cache::{CacheStats, FrameCache};
pub use frame::{frame_at, Frame};
pub use probe::{probe, ColorInfo, ColorMatrix, MediaInfo};
pub use proxy::{make_proxy, proxy_size, PROXY_KEYFRAMES, PROXY_SIDE};
pub use stream::{AudioStream, VideoStream};
pub use tool::{ffmpeg, ffmpeg_command, ffprobe, MediaError};
