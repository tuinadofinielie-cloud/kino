//! Analyse des images d'un clip, sur le processeur. Le résultat n'est jamais
//! écrit dans le projet directement : il devient des commandes ordinaires
//! (`SetClipAnimation`, `SetMaskAnimation`), annulables et modifiables.
//!
//! - [`track`] : suivre un point d'une image à l'autre (corrélation normalisée,
//!   affinage sous le pixel) ;
//! - [`follow`] : le suivi d'un point d'un clip de la timeline, et son
//!   application à un calque, à un masque, ou au clip lui-même (stabilisation).

pub mod follow;
pub mod geometry;
pub mod reframe;
pub mod scene;
pub mod silence;
pub mod track;

pub use follow::{apply, track_clip, Target, Track, TrackRequest, TrackSample};
pub use track::{Gray, Step, Tracker, TrackerOptions};
