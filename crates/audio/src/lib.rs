//! Note synthesis and mixing driven by simulation events.
//!
//! Every sound is computed, no sample files are used. [`Synth`] produces the sound sample by
//! sample and is meant for both the live preview and the video; [`mix`] runs it over a whole
//! [`Score`].

mod limiter;
mod reverb;
mod scale;
mod score;
mod synth;
mod timbre;
mod voice;
mod wav;

pub use scale::{MAX_STEP, pentatonic_hz};
pub use score::{Hit, MERGE_WINDOW, Score, merge_hits, mix};
pub use synth::{MAX_VOICES, Synth};
pub use timbre::Timbre;
pub use wav::write_wav;

/// Samples per second of everything this crate produces.
pub const SAMPLE_RATE: u32 = 48_000;

/// One stereo sample: left, right.
pub type Frame = [f32; 2];

/// Converts seconds to a whole number of samples.
fn samples(seconds: f64) -> usize {
    (seconds * f64::from(SAMPLE_RATE)).round() as usize
}
