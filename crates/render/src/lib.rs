//! Offscreen wgpu rendering of simulation snapshots.
//!
//! Everything is drawn into one offscreen texture of [`FRAME_WIDTH`] x [`FRAME_HEIGHT`]
//! pixels. The preview shows that texture and the export reads it back, so both
//! always come from the same drawing code.
//!
//! ```text
//! renderer.set_texts(&config.texts);
//! let mut effects = Effects::new(config.seed);
//! while !simulation.is_finished() {
//!     simulation.snapshot(&mut snapshot);
//!     effects.advance(&snapshot, &events);          // events of the frame before
//!     events.clear();
//!     renderer.render(&snapshot, &effects, config.look);   // may be skipped
//!     simulation.advance_frame(&mut events);
//! }
//! ```
//!
//! The editor uses a [`Compositor`] instead, which puts texts on top of pictures.

mod atlas;
mod captions;
mod color;
mod compositor;
mod effects;
mod error;
mod finale;
mod gpu;
mod machine;
mod overlay;
mod picture;
mod post;
mod quads;
mod readback;
mod renderer;
mod safe_area;
mod scene;
mod scene_pass;
mod style;
mod text;
mod themes;
mod title;

pub use captions::{Caption, captions};
pub use compositor::Compositor;
pub use effects::Effects;
pub use error::RenderError;
pub use gpu::Gpu;
pub use picture::{Image, Picture};
pub use readback::{FrameReader, FrameSource};
pub use renderer::FrameRenderer;
pub use safe_area::SafeArea;
pub use text::Rect;
pub use title::{Animation, AnimationKind, Text, TextStyle};
/// The wgpu version whose types appear in this crate's API.
pub use wgpu;

/// Width of every rendered frame in pixels.
pub const FRAME_WIDTH: u32 = 1080;
/// Height of every rendered frame in pixels.
pub const FRAME_HEIGHT: u32 = 1920;
/// Size of one frame in bytes: tightly packed RGBA, 8 bits per channel.
pub const FRAME_BYTES: usize = (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize;

/// The frame texture stores sRGB-encoded bytes; the preview and the export use them unchanged.
const STORAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Linear light that may be brighter than white. Needed for bloom and free of banding.
const LIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
