//! Cœur de Kino : le document de projet et les commandes qui le modifient.
//!
//! Règle d'architecture : on ne modifie JAMAIS un `Project` directement.
//! Tout passe par `Editor::apply(Command)`. L'interface, le terminal et les
//! agents IA utilisent donc exactement la même porte d'entrée, et l'undo/redo
//! fonctionne pour tout le monde.

mod command;
mod editor;
mod format;
mod model;
mod props;
pub mod subtitles;
mod time;
pub mod transcript;
mod value;

pub use command::{Command, EditError, TimeRange};
pub use editor::{Editor, History, Step, UNDO_LIMIT, USER};
pub use format::{LoadError, FORMAT_VERSION};
pub use model::*;
pub use props::{MaskPropSpec, PropGroup, PropSpec, BLEND_MODES, CLIP_PROPS, MASK_PROPS, MATTES};
pub use subtitles::{cues_of_track, parse_srt, read_srt_file, write_srt, Cue};
pub use time::{Fps, Time, TICKS_PER_SECOND};
pub use transcript::{Segment, Transcript, Word};
pub use value::{Color, Interp, Keyframe, Param, PathPoint, Point, Value};
