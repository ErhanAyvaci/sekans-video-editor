//! Deterministic physics and game modes in pure Rust.
//!
//! [`Simulation`] plays a [`GameMode`] one video frame at a time. Preview, sound and export all go
//! through it, so they agree on what happens at which second of the video.
//!
//! Units: positions and lengths are pixels of the 1080x1920 video with y growing downwards, speeds
//! are pixels per second, times are seconds and angles are radians. Angle 0 points right and
//! growing angles turn clockwise on screen.

mod event;
pub mod hunt;
mod mode;
mod multiplier;
pub mod physics;
mod simulation;
mod snapshot;
mod time;

pub use event::{EventKind, SimEvent, TimedEvent};
pub use mode::{GameMode, RunStatus};
pub use sekans_styles::{Arm, Material, Part, Shape};
pub use simulation::Simulation;
pub use snapshot::{Arena, Ball, Finale, Outcome, Snapshot};
pub use time::{
    FINALE_BURST_AT, FINALE_DURATION, FINALE_RESULT_AT, FRAMES_PER_SECOND, Speed, StepRate,
};
