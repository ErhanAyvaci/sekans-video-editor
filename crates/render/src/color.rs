/// An opaque 8-bit sRGB color, as written in design tools and config files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Srgb(pub(crate) [u8; 3]);

impl Srgb {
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

    /// Linear light, brightened by `power`. Values above 1 are light that the tone curve of the
    /// look brings back into range.
    pub(crate) fn times(self, power: f32) -> [f32; 3] {
        self.to_linear().map(|channel| channel * power)
    }
}

#[cfg(test)]
mod tests {
    use super::Srgb;

    #[test]
    fn srgb_converts_to_linear_light() {
        assert_eq!(Srgb([0; 3]).to_linear(), [0.0; 3]);
        assert_eq!(Srgb([255; 3]).to_linear(), [1.0; 3]);
        let [mid, ..] = Srgb([128, 128, 128]).to_linear();
        assert!((mid - 0.215_86).abs() < 1e-4, "got {mid}");
    }
}
