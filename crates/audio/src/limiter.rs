use std::collections::VecDeque;

use crate::Frame;

/// Highest sample value. The distance to 1.0 leaves room for peaks between samples and for the
/// small overshoot of AAC.
pub(crate) const CEILING: f32 = 0.8;

/// Look-ahead in samples (5 ms); the output is late by this much.
pub(crate) const LATENCY: usize = 240;

/// Lowers the volume smoothly just before a peak, so that it never exceeds [`CEILING`].
pub(crate) struct Limiter {
    delay: VecDeque<Frame>,
    /// Smallest required gain in the look-ahead window; increasing values with their time.
    minimum: VecDeque<(u64, f32)>,
    gains: VecDeque<f32>,
    gain_sum: f64,
    held: f32,
    time: u64,
}

impl Limiter {
    pub fn new() -> Self {
        // Each queue briefly holds one value more than the window. With the room for it, `next`
        // never allocates.
        let mut limiter = Self {
            delay: VecDeque::with_capacity(LATENCY + 1),
            minimum: VecDeque::with_capacity(LATENCY + 2),
            gains: VecDeque::with_capacity(LATENCY + 1),
            gain_sum: 0.0,
            held: 1.0,
            time: 0,
        };
        limiter.reset();
        limiter
    }

    /// Forgets everything heard so far. Never allocates.
    pub fn reset(&mut self) {
        self.delay.clear();
        self.delay.resize(LATENCY, [0.0; 2]);
        self.minimum.clear();
        self.gains.clear();
        self.gains.resize(LATENCY, 1.0);
        self.gain_sum = LATENCY as f64;
        self.held = 1.0;
        self.time = 0;
    }

    pub fn next(&mut self, input: Frame) -> Frame {
        /// Share of the way back to full volume per sample (about 120 ms).
        const RECOVERY: f32 = 1.0 / 5760.0;
        let peak = input[0].abs().max(input[1].abs());
        let needed = if peak > CEILING { CEILING / peak } else { 1.0 };
        while self.minimum.back().is_some_and(|&(_, gain)| gain >= needed) {
            self.minimum.pop_back();
        }
        self.minimum.push_back((self.time, needed));
        while self
            .minimum
            .front()
            .is_some_and(|&(time, _)| time + (LATENCY as u64) < self.time)
        {
            self.minimum.pop_front();
        }
        self.time += 1;

        let target = self.minimum.front().map_or(1.0, |&(_, gain)| gain);
        self.held = target.min(self.held + (1.0 - self.held) * RECOVERY);

        // The average over the window turns the steps into ramps. Every value in it already
        // covers the sample that leaves the delay now, so the ceiling holds.
        self.gains.push_back(self.held);
        self.gain_sum += f64::from(self.held);
        if let Some(oldest) = self.gains.pop_front() {
            self.gain_sum -= f64::from(oldest);
        }
        let gain = (self.gain_sum / LATENCY as f64) as f32;

        self.delay.push_back(input);
        let delayed = self.delay.pop_front().unwrap_or_default();
        delayed.map(|sample| (sample * gain).clamp(-CEILING, CEILING))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sudden_loud_signal_stays_below_the_ceiling_without_being_cut() {
        let mut limiter = Limiter::new();
        let sine = |n: usize| (n as f32 * 0.05).sin() * if n > 1000 { 6.0 } else { 0.3 };
        let input: Vec<f32> = (0..20_000).map(sine).collect();
        let mut clipped = 0;
        for (n, &sample) in input.iter().enumerate() {
            let out = limiter.next([sample, -sample]);
            assert!(out[0].abs() <= CEILING && out[1].abs() <= CEILING);
            if out[0].abs() >= CEILING {
                clipped += 1;
            }
            if (LATENCY..1000).contains(&n) {
                let expected = input[n - LATENCY];
                assert!(
                    (out[0] - expected).abs() < 0.3,
                    "quiet part must keep its shape"
                );
            }
        }
        // Touching the ceiling at a crest is fine, a flat top is not.
        assert!(clipped < 400, "{clipped} samples were cut");
    }

    #[test]
    fn quiet_sound_passes_unchanged() {
        let mut limiter = Limiter::new();
        for n in 0..2000 {
            let out = limiter.next([n as f32 * 1e-4, 0.0]);
            if n >= LATENCY {
                assert!((out[0] - (n - LATENCY) as f32 * 1e-4).abs() < 1e-6);
            }
        }
    }
}
