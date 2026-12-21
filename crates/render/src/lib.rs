//! Offscreen wgpu rendering of simulation snapshots.
//!
//! Everything is drawn into one offscreen texture of [`FRAME_WIDTH`] x [`FRAME_HEIGHT`]
//! pixels. The preview shows that texture and the export reads it back, so both
//! always come from the same drawing code.

mod error;
mod gpu;
mod readback;
mod renderer;
mod scene;
pub mod test_card;

pub use error::RenderError;
pub use gpu::Gpu;
pub use renderer::FrameRenderer;
pub use scene::{Circle, Scene, Srgb};
/// The wgpu version whose types appear in this crate's API.
pub use wgpu;

/// Width of every rendered frame in pixels.
pub const FRAME_WIDTH: u32 = 1080;
/// Height of every rendered frame in pixels.
pub const FRAME_HEIGHT: u32 = 1920;
/// Size of one frame in bytes: tightly packed RGBA, 8 bits per channel.
pub const FRAME_BYTES: usize = (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize;
