//! Combines simulation, rendering and audio into an MP4 file.
//!
//! For now this crate holds the FFmpeg layer: encoder selection, frame streaming and
//! verification of the result.

mod encoder;
mod error;
mod ffmpeg;
mod probe;
mod writer;

pub use encoder::{Encoder, EncoderChoice, Rejected, select_encoder, try_encoder};
pub use error::{ExportError, FfmpegFailure};
pub use ffmpeg::FfmpegTools;
pub use probe::{AudioInfo, MediaInfo, probe};
pub use writer::{EncodedVideo, Mp4Writer};

/// Size and frame rate of the exported video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSpec {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl VideoSpec {
    /// Vertical 1080x1920 video at 60 FPS.
    pub const SHORTS: Self = Self {
        width: 1080,
        height: 1920,
        fps: 60,
    };

    /// Byte length of one tightly packed RGBA8 frame.
    pub fn frame_len(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}
