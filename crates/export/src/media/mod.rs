//! Reads videos and sounds that were made elsewhere.
//!
//! Every source counts as a sequence of 60 pictures per second. Frame `n` is what a player shows
//! `n / 60` seconds after the first picture, whatever the frame rate of the file, and the sound is
//! placed on the same clock. All reading is streamed.
//!
//! [`inspect`] tells what a file holds, [`FrameSource`] and [`SoundSource`] read it, and
//! [`Proxy`] is a small copy with instant access to every frame.

mod cache;
mod frames;
mod inspect;
mod jpeg;
mod proxy;
mod sound;

use std::path::PathBuf;

pub use cache::{ProxySource, prune_proxies};
pub use frames::FrameSource;
pub use inspect::{MediaFile, VideoTrack, inspect};
pub use proxy::Proxy;
pub use sound::SoundSource;

use crate::ExportError;

/// Frames per second of every source.
const FPS: u64 = sekans_sim::FRAMES_PER_SECOND as u64;
/// Stereo samples that belong to one frame.
pub const SAMPLES_PER_FRAME: usize = sekans_audio::SAMPLE_RATE as usize / FPS as usize;

fn args<const N: usize>(items: [&str; N]) -> [PathBuf; N] {
    items.map(PathBuf::from)
}

/// Blames the file when FFmpeg gives up on it.
fn blame(path: &std::path::Path, error: ExportError) -> ExportError {
    match error {
        ExportError::Ffmpeg { stderr, .. } => ExportError::MediaUnsupported {
            path: path.to_path_buf(),
            detail: stderr,
        },
        other => other,
    }
}
