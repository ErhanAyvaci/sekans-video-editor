use std::f32::consts::{FRAC_PI_4, PI, TAU};

use sekans_config::Timbre;

use crate::level::Group;
use crate::timbre::recipe;
use crate::{Frame, SAMPLE_RATE};

const RATE: f32 = SAMPLE_RATE as f32;
const MAX_PARTIALS: usize = 8;

/// Time in which a voice is silenced when another note needs its place.
const RELEASE_SECONDS: f32 = 0.004;

/// Small repeatable random generator for noise and natural variation.
pub(crate) struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    /// Next value in -1.0..1.0.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// How a note is struck.
#[derive(Clone, Copy)]
pub(crate) struct Strike {
    pub group: Group,
    pub timbre: Timbre,
    pub hz: f32,
    /// 0.0..=1.0. A harder strike is louder and brighter.
    pub velocity: f32,
    /// -1.0 is left, 1.0 is right.
    pub pan: f32,
    pub gain: f32,
    /// Factor on the decay times.
    pub length: f32,
}

/// A decaying sine: a rotating vector that shrinks every sample.
#[derive(Clone, Copy, Default)]
struct Mode {
    re: f32,
    im: f32,
    turn_re: f32,
    turn_im: f32,
}

impl Mode {
    /// Starts at zero, so the wave itself has no jump.
    fn new(hz: f32, level: f32, t60: f32) -> Self {
        let decay = 0.001_f32.powf(1.0 / (t60 * RATE));
        let (sin, cos) = (TAU * hz / RATE).sin_cos();
        Self {
            re: level,
            im: 0.0,
            turn_re: cos * decay,
            turn_im: sin * decay,
        }
    }

    fn next(&mut self) -> f32 {
        let out = self.im;
        (self.re, self.im) = (
            self.re * self.turn_re - self.im * self.turn_im,
            self.re * self.turn_im + self.im * self.turn_re,
        );
        out
    }

    fn level(&self) -> f32 {
        self.re.hypot(self.im)
    }
}

/// One sounding note.
pub(crate) struct Voice {
    pub group: Group,
    /// Left and right copies, slightly apart in frequency.
    modes: [[Mode; 2]; MAX_PARTIALS],
    count: usize,
    side_gain: Frame,
    noise: Rng,
    noise_level: f32,
    noise_decay: f32,
    noise_filter: [f32; 2],
    noise_cutoff: f32,
    age: u32,
    attack: u32,
    /// Samples left of the fade-out, once it has started.
    release: Option<u32>,
}

impl Voice {
    pub fn new(strike: Strike, seed: u32) -> Self {
        let recipe = recipe(strike.timbre);
        // Hashed so that consecutive notes get unrelated noise.
        let mut rng = Rng::new(seed.wrapping_add(1).wrapping_mul(0x9E37_79B9));
        for _ in 0..4 {
            rng.next();
        }
        let velocity = strike.velocity.clamp(0.0, 1.0);
        let level = strike.gain * recipe.gain * velocity;
        // Small bars ring shorter than large ones.
        let length = strike.length * (261.6 / strike.hz).powf(0.45);

        let mut modes = [[Mode::default(); 2]; MAX_PARTIALS];
        let mut count = 0;
        for (index, partial) in recipe.partials.iter().take(MAX_PARTIALS).enumerate() {
            let hz = strike.hz * partial.ratio;
            // Very high partials are only harsh, and near 24 kHz they would alias.
            let mut amount = level * partial.level / (1.0 + (hz / 6000.0).powi(4));
            if hz > 14_000.0 {
                continue;
            }
            if index > 0 {
                // No two strikes hit exactly the same spot.
                amount *= velocity.sqrt() * (1.0 + 0.2 * rng.next());
            }
            if index % 2 == 1 {
                // Alternating signs lower the peak of the attack without changing its sound.
                amount = -amount;
            }
            for (side, cents) in [-recipe.detune / 2.0, recipe.detune / 2.0]
                .into_iter()
                .enumerate()
            {
                let hz = hz * (cents / 1200.0).exp2();
                modes[count][side] = Mode::new(hz, amount, partial.t60 * length);
            }
            count += 1;
        }

        // Kept away from the edges: a note in only one earphone sounds unnatural.
        let angle = (1.0 + strike.pan.clamp(-1.0, 1.0) * 0.6) * FRAC_PI_4;
        let (noise_level, noise_seconds, noise_cutoff) = recipe.noise;
        Self {
            group: strike.group,
            modes,
            count,
            side_gain: [angle.cos(), angle.sin()],
            noise: rng,
            noise_level: level * noise_level * velocity,
            noise_decay: 0.001_f32.powf(1.0 / (noise_seconds * 3.0 * RATE)),
            noise_filter: [0.0; 2],
            noise_cutoff: 1.0 - (-TAU * noise_cutoff / RATE).exp(),
            age: 0,
            attack: (recipe.attack * RATE) as u32,
            release: None,
        }
    }

    pub fn next(&mut self) -> Frame {
        let mut out = [0.0; 2];
        for pair in &mut self.modes[..self.count] {
            out[0] += pair[0].next();
            out[1] += pair[1].next();
        }

        // White noise through two low-passes becomes a soft thud. The factor makes up for the
        // energy that the filters remove.
        let makeup = (1.0 / self.noise_cutoff).sqrt();
        self.noise_filter[0] +=
            self.noise_cutoff * (self.noise.next() * makeup - self.noise_filter[0]);
        self.noise_filter[1] += self.noise_cutoff * (self.noise_filter[0] - self.noise_filter[1]);
        let thud = self.noise_filter[1] * self.noise_level;
        self.noise_level *= self.noise_decay;

        let mut envelope = 1.0;
        if self.age < self.attack {
            envelope = ramp(self.age as f32 / self.attack as f32);
            self.age += 1;
        }
        if let Some(left) = &mut self.release {
            *left = left.saturating_sub(1);
            envelope *= ramp(*left as f32 / (RELEASE_SECONDS * RATE));
        }
        [
            (out[0] + thud) * self.side_gain[0] * envelope,
            (out[1] + thud) * self.side_gain[1] * envelope,
        ]
    }

    /// Starts a short fade-out.
    pub fn release(&mut self) {
        self.release.get_or_insert((RELEASE_SECONDS * RATE) as u32);
    }

    pub fn is_releasing(&self) -> bool {
        self.release.is_some()
    }

    /// Current strength, used to find the least audible voice.
    pub fn level(&self) -> f32 {
        let modes = self.modes[..self.count].iter();
        modes.map(|pair| pair[0].level()).sum::<f32>() + self.noise_level
    }

    pub fn is_finished(&self) -> bool {
        const INAUDIBLE: f32 = 1e-5;
        self.release == Some(0) || self.level() < INAUDIBLE
    }
}

/// Smooth curve from 0 at 0 to 1 at 1 without corners.
pub(crate) fn ramp(position: f32) -> f32 {
    0.5 - 0.5 * (PI * position.clamp(0.0, 1.0)).cos()
}
