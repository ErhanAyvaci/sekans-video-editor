//! Video projects: clips, texts and sounds on a timeline. Only data and rules, no files.
//!
//! Time is always counted in whole frames of a 60 FPS video. Positions on the timeline are `u64`,
//! positions inside a source file or simulation are `u32`.

mod edit_clips;
mod edit_layers;
mod history;
mod json;
pub mod limits;
mod model;
#[cfg(test)]
mod random_edits;
mod timeline;
mod validate;

pub use history::History;
pub use json::ProjectError;
pub use model::{
    Animation, AnimationKind, Clip, Crop, Point, Project, SoundKind, SoundLayer, Source, TextLayer,
    TextStyle,
};
pub use timeline::{ClipFrame, ScriptLine, SoundSpan};
pub use validate::{Item, Problem};

/// Layout of the JSON text that this version writes.
pub const SCHEMA_VERSION: u32 = 2;
