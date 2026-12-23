//! Allowed values.

use std::ops::RangeInclusive;

/// Percent of the normal speed.
pub const SPEED: RangeInclusive<u32> = 25..=400;
/// 1 is the original loudness.
pub const VOLUME: RangeInclusive<f32> = 0.0..=2.0;
pub const ZOOM: RangeInclusive<f32> = 1.0..=4.0;
/// Center of a crop, as a share of the width and height of the source.
pub const CROP_CENTER: RangeInclusive<f32> = 0.0..=1.0;
/// Center of a text, in pixels of the 1080x1920 picture.
pub const TEXT_X: RangeInclusive<f32> = 0.0..=1080.0;
pub const TEXT_Y: RangeInclusive<f32> = 0.0..=1920.0;
/// Letter size in pixels.
pub const TEXT_SIZE: RangeInclusive<f32> = 10.0..=400.0;
pub const TEXT_MAX_CHARS: usize = 500;
pub const TRANSCRIPT_MAX_CHARS: usize = 5000;
/// Undo steps that are kept.
pub const UNDO_STEPS: usize = 200;
