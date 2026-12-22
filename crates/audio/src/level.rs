use sekans_config::SoundConfig;

use crate::unit;

/// A volume that can change while something sounds.
pub(crate) struct Level {
    now: f32,
    target: f32,
}

impl Level {
    pub fn new(volume: f32) -> Self {
        let volume = unit(volume);
        Self {
            now: volume,
            target: volume,
        }
    }

    pub fn set(&mut self, volume: f32) {
        self.target = unit(volume);
    }

    /// Factor for the next sample. Moves to a new volume within a few hundredths of a second,
    /// without a step.
    pub fn next(&mut self) -> f32 {
        let missing = self.target - self.now;
        self.now = if missing.abs() < 1e-4 {
            self.target
        } else {
            self.now + missing / 480.0
        };
        self.now
    }
}

/// What a note belongs to. The user sets the volume of each group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Hit,
    Milestone,
    /// The chord at the end and the burst.
    Finale,
}

/// The volume of every [`Group`].
pub(crate) struct Levels([Level; 3]);

impl Levels {
    pub fn new(config: &SoundConfig) -> Self {
        Self(volumes(config).map(Level::new))
    }

    pub fn set(&mut self, config: &SoundConfig) {
        for (level, volume) in self.0.iter_mut().zip(volumes(config)) {
            level.set(volume);
        }
    }

    /// Factors for the next sample, to be indexed with `Group as usize`.
    pub fn next(&mut self) -> [f32; 3] {
        self.0.each_mut().map(Level::next)
    }
}

/// In the order of [`Group`].
fn volumes(config: &SoundConfig) -> [f32; 3] {
    [
        config.hit_volume,
        config.milestone_volume,
        config.finale_volume,
    ]
}
