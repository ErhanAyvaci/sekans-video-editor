use std::f32::consts::TAU;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

/// Random numbers of the game. They depend on the seed only.
pub(super) struct Random(ChaCha8Rng);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(ChaCha8Rng::seed_from_u64(seed))
    }

    /// In 0.0..1.0.
    pub fn unit(&mut self) -> f32 {
        // The 24 highest bits are what an f32 below 1 can hold.
        (self.0.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// Vector of length 1.
    pub fn direction(&mut self) -> [f32; 2] {
        let (sin, cos) = (self.unit() * TAU).sin_cos();
        [cos, sin]
    }

    /// Point of a disc around 0, everywhere equally likely.
    pub fn in_disc(&mut self, radius: f32) -> [f32; 2] {
        let distance = radius * self.unit().sqrt();
        self.direction().map(|value| value * distance)
    }
}
