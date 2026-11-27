//! Rendu sur la carte graphique (wgpu), et mixage du son (`mix_sequence`, sans carte).
//!
//! Toutes les images de travail sont en lumière linéaire, alpha prémultiplié,
//! 16 bits flottants : on ne passe en sRGB 8 bits qu'à l'entrée (image
//! décodée) et à la sortie (écran, fichier).

mod audio_fx;
mod compose;
mod effects;
mod gpu;
mod image;
mod lut;
mod masks;
mod mix;
mod png_io;
mod proxy;
mod scopes;
mod streams;
pub mod text;

pub use audio_fx::EffectsCache;
pub use compose::{render_sequence, FrameSource, MediaFrames, Rendered};
pub use effects::{EffectKind, EffectParam, EffectRegistry, EffectSpec, Effects, ParamKind, PRELUDE};
pub use gpu::{Gpu, RenderError};
pub use image::{DisplayImage, Image, WORK_FORMAT};
pub use mix::{mix_sequence, sample_at, sample_time, MediaSounds, Mixed, SoundSource, MIX_CHANNELS};
pub use png_io::{read_png, write_png};
pub use proxy::{Proxy, ProxyFrames, ProxyMap};
pub use scopes::{scopes, SCOPE_SIZE};
pub use streams::StreamFrames;
/// La version de wgpu utilisée, pour les crates qui partagent la carte.
pub use wgpu;
