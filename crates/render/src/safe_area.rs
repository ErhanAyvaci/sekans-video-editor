use crate::{FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH};

/// The part of the frame that the buttons and texts of video apps leave free.
///
/// The renderer keeps all texts inside of [`STANDARD`](Self::STANDARD) but never draws the area
/// itself: [`layer`](Self::layer) is a picture of its own for the preview to put on top, so it
/// cannot end up in an exported frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafeArea {
    /// Covered pixels at the top.
    pub top: u32,
    /// Covered pixels at the bottom.
    pub bottom: u32,
    /// Covered pixels on the right, below [`right_from`](Self::right_from) only.
    pub right: u32,
    /// Row from which the right side is covered.
    pub right_from: u32,
}

/// Premultiplied sRGB colors of the layer.
const TINT: [u8; 4] = [64, 11, 19, 74];
const STRIPE: [u8; 4] = [104, 19, 31, 112];
const EDGE: [u8; 4] = [230, 72, 92, 230];

const STRIPE_SPACING: u32 = 48;
const STRIPE_WIDTH: u32 = 12;
const EDGE_WIDTH: u32 = 4;

impl SafeArea {
    /// Approximate values for TikTok, Reels and Shorts together.
    pub const STANDARD: Self = Self {
        top: 200,
        bottom: 420,
        right: 160,
        right_from: 1000,
    };

    /// Whether the pixel is free.
    pub fn contains(&self, x: u32, y: u32) -> bool {
        let covered_right = if y >= self.right_from { self.right } else { 0 };
        y >= self.top
            && y < FRAME_HEIGHT.saturating_sub(self.bottom)
            && x < FRAME_WIDTH.saturating_sub(covered_right)
    }

    /// A picture of the size of the frame that marks the covered parts and is transparent
    /// elsewhere: premultiplied sRGB RGBA, top row first
    /// ([`FRAME_BYTES`](crate::FRAME_BYTES) bytes). It only depends on the area, so one call is
    /// enough.
    pub fn layer(&self) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(FRAME_BYTES);
        for y in 0..FRAME_HEIGHT {
            for x in 0..FRAME_WIDTH {
                pixels.extend_from_slice(&self.color(x, y));
            }
        }
        pixels
    }

    fn color(&self, x: u32, y: u32) -> [u8; 4] {
        if self.contains(x, y) {
            return [0; 4];
        }
        // The edge lies in the covered part, so nothing free is hidden.
        let near = |x: u32| {
            self.contains(x, y)
                || self.contains(x, y + EDGE_WIDTH)
                || self.contains(x, y.saturating_sub(EDGE_WIDTH))
        };
        if near(x) || near(x.saturating_sub(EDGE_WIDTH)) {
            EDGE
        } else if (x + y) % STRIPE_SPACING < STRIPE_WIDTH {
            STRIPE
        } else {
            TINT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layer_marks_exactly_the_covered_parts() {
        let area = SafeArea::STANDARD;
        let layer = area.layer();
        assert_eq!(layer.len(), FRAME_BYTES);
        let transparent = |x: u32, y: u32| {
            let start = ((y * FRAME_WIDTH + x) * 4) as usize;
            layer[start..start + 4] == [0; 4]
        };
        for (x, y, free) in [
            (540, 199, false),
            (540, 200, true),
            (0, 1499, true),
            (0, 1500, false),
            (1079, 999, true),
            (919, 1000, true),
            (920, 1000, false),
            (1079, 1499, false),
        ] {
            assert_eq!(area.contains(x, y), free, "({x}, {y})");
            assert_eq!(transparent(x, y), free, "({x}, {y})");
        }
        // Premultiplied colors are never brighter than their opacity.
        assert!(layer.chunks(4).all(|p| p[..3].iter().all(|&c| c <= p[3])));
    }
}
