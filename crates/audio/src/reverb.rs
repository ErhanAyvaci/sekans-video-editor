use crate::{Frame, SAMPLE_RATE};

const LINES: usize = 8;

/// Delay lengths in samples (23 to 52 ms). Primes, so that the echoes do not line up.
const DELAYS: [usize; LINES] = [1103, 1277, 1429, 1601, 1801, 2003, 2239, 2503];

/// Seconds until the echo has fallen by 60 dB.
const T60: f32 = 0.7;

/// Short room echo made of eight delay lines that feed each other.
pub(crate) struct Reverb {
    lines: [Vec<f32>; LINES],
    positions: [usize; LINES],
    /// Low-pass per line: walls absorb high frequencies first.
    damping: [f32; LINES],
    feedback: [f32; LINES],
}

impl Reverb {
    pub fn new() -> Self {
        Self {
            lines: DELAYS.map(|length| vec![0.0; length]),
            positions: [0; LINES],
            damping: [0.0; LINES],
            feedback: DELAYS
                .map(|length| 0.001_f32.powf(length as f32 / (T60 * SAMPLE_RATE as f32))),
        }
    }

    pub fn next(&mut self, input: Frame) -> Frame {
        const DAMPING: f32 = 0.45;
        let mut taps = [0.0; LINES];
        for (i, tap) in taps.iter_mut().enumerate() {
            let delayed = self.lines[i][self.positions[i]];
            self.damping[i] += (1.0 - DAMPING) * (delayed - self.damping[i]);
            *tap = self.damping[i] * self.feedback[i];
        }
        // A Householder mix spreads every echo over all lines without adding energy.
        let shared = taps.iter().sum::<f32>() * 2.0 / LINES as f32;
        let mut out = [0.0; 2];
        for i in 0..LINES {
            let side = i % 2;
            self.lines[i][self.positions[i]] = audible(input[side] + taps[i] - shared);
            self.positions[i] = (self.positions[i] + 1) % DELAYS[i];
            // Alternating signs keep the echo from building up in the middle.
            out[side] += if i % 4 < 2 { taps[i] } else { -taps[i] };
        }
        out
    }
}

/// Replaces the last remains of an echo by zero. Computing with such tiny numbers is slow, and
/// the live preview may be silent for a long time.
fn audible(sample: f32) -> f32 {
    if sample.abs() < 1e-15 { 0.0 } else { sample }
}
