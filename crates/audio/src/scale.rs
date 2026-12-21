/// Highest step of the scale. Notes above it would be piercing, so they stay here.
pub const MAX_STEP: u32 = 13;

/// Frequency of a C major pentatonic step: 0 is C4, every fifth step is an octave higher.
///
/// Steps above [`MAX_STEP`] (G6) give the frequency of `MAX_STEP`.
pub fn pentatonic_hz(step: u32) -> f32 {
    const C4: f32 = 261.625_58;
    const SEMITONES: [u32; 5] = [0, 2, 4, 7, 9];
    let step = step.min(MAX_STEP);
    let semitones = step / 5 * 12 + SEMITONES[(step % 5) as usize];
    C4 * (semitones as f32 / 12.0).exp2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rises_and_then_stays_at_the_limit() {
        for step in 1..=MAX_STEP {
            assert!(pentatonic_hz(step) > pentatonic_hz(step - 1));
        }
        assert_eq!(pentatonic_hz(1000), pentatonic_hz(MAX_STEP));
        assert!((pentatonic_hz(5) - 2.0 * pentatonic_hz(0)).abs() < 0.01);
    }
}
