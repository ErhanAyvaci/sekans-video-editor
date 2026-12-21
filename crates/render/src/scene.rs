/// An opaque 8-bit sRGB color, as written in design tools and config files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Srgb(pub [u8; 3]);

impl Srgb {
    pub const BLACK: Self = Self([0, 0, 0]);
    pub const WHITE: Self = Self([255, 255, 255]);

    /// Linear light channels in 0..=1.
    pub(crate) fn to_linear(self) -> [f32; 3] {
        self.0.map(|channel| {
            let value = f32::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    }
}

/// A circle in frame pixels: origin at the top left, y pointing down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub center: [f32; 2],
    pub radius: f32,
    pub color: Srgb,
    /// Width of an outline centered on the radius, or `None` for a filled circle.
    pub stroke: Option<f32>,
}

/// Everything visible in one frame. Later circles cover earlier ones.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub background: Srgb,
    pub circles: Vec<Circle>,
}

#[cfg(test)]
mod tests {
    use super::Srgb;

    #[test]
    fn srgb_converts_to_linear_light() {
        assert_eq!(Srgb::BLACK.to_linear(), [0.0; 3]);
        assert_eq!(Srgb::WHITE.to_linear(), [1.0; 3]);
        let [mid, ..] = Srgb([128, 128, 128]).to_linear();
        assert!((mid - 0.215_86).abs() < 1e-4, "got {mid}");
    }
}
