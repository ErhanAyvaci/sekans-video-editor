//! Combines simulation, rendering and audio into an MP4 file.
//!
//! [`export_video`] does everything. The parts it is made of are public as well: encoder selection,
//! frame streaming, output files and verification of the result.
//!
//! [`export_project`] does the same for a project of the editor.
//!
//! [`media`] reads videos and sounds that were made elsewhere.

mod cancel;
mod draw;
mod encoder;
mod error;
mod export;
mod ffmpeg;
pub mod media;
mod output;
mod probe;
mod process;
pub mod project;
mod script;
mod stream;
mod writer;

pub use cancel::CancelToken;
pub use draw::draw_frames;
pub use encoder::{Encoder, EncoderChoice, Rejected, select_encoder, try_encoder};
pub use error::{ExportError, FfmpegFailure};
pub use export::{Export, ExportJob, Progress, Stage, default_folder, export_video};
pub use ffmpeg::FfmpegTools;
pub use output::{OutputDate, OutputFiles, PublishedFiles};
pub use probe::{AudioInfo, MediaInfo, probe};
pub use project::{ProjectJob, export_project};
pub use script::{ScreenText, script_text};
pub use writer::{ExportedVideo, Mp4Writer};

/// Size and frame rate of the exported video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSpec {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl VideoSpec {
    /// Vertical 1080x1920 video at the frame rate of the simulation.
    pub const SHORTS: Self = Self {
        width: 1080,
        height: 1920,
        fps: sekans_sim::FRAMES_PER_SECOND,
    };

    /// Byte length of one tightly packed RGBA8 frame.
    pub fn frame_len(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}
