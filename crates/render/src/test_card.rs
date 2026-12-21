//! A fixed test scene for checking position, orientation and color by eye and in tests.

use crate::{Circle, Scene, Srgb};

/// White ring with six filled circles. The layout has no symmetry, so a flipped,
/// mirrored or skewed image is easy to spot. The gray circle reveals gamma mistakes.
pub fn scene() -> Scene {
    let filled = |x, y, radius, rgb| Circle {
        center: [x, y],
        radius,
        color: Srgb(rgb),
        stroke: None,
    };
    Scene {
        background: Srgb::BLACK,
        circles: vec![
            Circle {
                center: [540.0, 800.0],
                radius: 400.0,
                color: Srgb::WHITE,
                stroke: Some(6.0),
            },
            filled(540.0, 800.0, 40.0, [230, 40, 40]),
            filled(400.0, 600.0, 90.0, [255, 210, 63]),
            filled(700.0, 680.0, 60.0, [255, 140, 30]),
            filled(330.0, 960.0, 50.0, [60, 200, 90]),
            filled(660.0, 1020.0, 110.0, [47, 107, 255]),
            filled(500.0, 1080.0, 30.0, [128, 128, 128]),
        ],
    }
}
