//! Note synthesis and mixing driven by simulation events.
//!
//! Every sound is computed, no sample files are used. [`Player`] turns events into sound sample
//! by sample, for the live preview. [`mix`] runs the same player over a whole [`Score`], for the
//! video, so both sound the same.
//!
//! [`Mixer`] plays finished sounds together on the timeline of the editor.

mod crowd;
mod cue;
mod level;
mod limiter;
mod mixer;
mod player;
mod reverb;
mod scale;
mod score;
mod synth;
mod timbre;
mod timeline;
mod voice;
mod wav;

pub use cue::{Cue, Note, Sound, Source};
pub use mixer::{Memory, Mixer, Samples, Track, mix_down};
pub use player::Player;
pub use scale::{MAX_STEP, pentatonic_hz};
pub use score::{AudioError, MAX_DURATION, Score, mix};
pub use synth::MAX_VOICES;
pub use timeline::MERGE_WINDOW;
pub use wav::write_wav;

/// Samples per second of everything this crate produces.
pub const SAMPLE_RATE: u32 = 48_000;

/// One stereo sample: left, right.
pub type Frame = [f32; 2];

/// Converts seconds to a whole number of samples. Negative times and NaN give 0.
fn samples(seconds: f64) -> u64 {
    (seconds * f64::from(SAMPLE_RATE)).round() as u64
}

/// Limits a value to 0.0..=1.0. NaN and infinity give 0.
fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
