//! Lucky numbers and the "Rastgele" button.

use std::hash::{BuildHasher as _, RandomState};

use sekans_config::{BladeMotion, ProjectConfig, SpawnRule};

use super::{ball_mut, fit};

/// SplitMix64. Only picks settings; the simulation has its own generator.
pub struct Rng(u64);

impl Rng {
    #[cfg(test)]
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The standard library gets the keys of its hash maps from the operating system.
    pub fn from_system() -> Self {
        Self(RandomState::new().hash_one("sekans"))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// One of `first`, `first + step`, ... up to `last`.
    pub fn step(&mut self, first: u32, last: u32, step: u32) -> u32 {
        let choices = u64::from((last - first) / step) + 1;
        first + (self.next() % choices) as u32 * step
    }

    pub fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[(self.next() % all.len() as u64) as usize]
    }

    /// Short enough to be written down.
    pub fn seed(&mut self) -> u64 {
        u64::from(self.step(1, 999_999_999, 1))
    }
}

/// Default settings with a lucky number of their own; otherwise every video would be the same.
pub fn fresh(rng: &mut Rng) -> ProjectConfig {
    ProjectConfig {
        seed: rng.seed(),
        ..Default::default()
    }
}

/// New game settings from narrow ranges that look good. Texts, sound and look stay.
///
/// The ranges are a first choice; T1.10 tunes them together with the templates.
pub fn shuffled(config: &ProjectConfig, rng: &mut Rng) -> ProjectConfig {
    let mut config = config.clone();
    config.seed = rng.seed();

    let ball = ball_mut(&mut config);
    ball.ball_radius = rng.step(14, 32, 1) as f32 / 2.0;
    // Leaves some room, so that the finale does not start in a solid block of balls.
    let roomy = fit::most_balls(ball.ball_radius) * 9 / 10;
    let goals = [200, 250, 300, 400, 500, 750, 1000, 1500];
    let fitting = goals.partition_point(|goal| *goal <= roomy);
    ball.goal = rng.pick(&goals[..fitting]);
    ball.max_balls = ball.goal;
    ball.initial_balls = rng.step(1, 5, 1);
    ball.gravity = rng.step(600, 1200, 50) as f32;
    ball.bounce = rng.step(85, 97, 1) as f32 / 100.0;
    ball.max_speed = rng.step(1200, 2000, 100) as f32;

    ball.spawn_rule = rng.pick(&SpawnRule::ALL);
    ball.min_impact_speed = rng.step(60, 120, 10) as f32;
    ball.ball_cooldown = rng.step(15, 40, 5) as f32 / 100.0;

    ball.blade_motion = rng.pick(&BladeMotion::ALL);
    ball.blade_thickness = rng.step(12, 22, 1) as f32;
    ball.blade_length = match ball.blade_motion {
        BladeMotion::Spin | BladeMotion::Opposed | BladeMotion::Scissors => rng.step(220, 320, 10),
        BladeMotion::Press => rng.step(320, 480, 10),
    } as f32;
    if ball.blade_motion == BladeMotion::Spin {
        ball.blade_count = rng.step(3, 8, 1);
        ball.blade_speed = rng.step(5, 16, 1) as f32 / 10.0 * rng.pick(&[1.0, -1.0]);
    } else {
        ball.squeeze_duration = rng.step(15, 35, 5) as f32 / 10.0;
    }
    ball.time_limit = rng.step(30, 60, 5) as f32;
    config
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use sekans_config::{Look, Timbre};

    use super::*;
    use crate::settings::ball;

    #[test]
    fn shuffled_settings_are_always_valid_and_keep_the_users_style() {
        let mut rng = Rng::new(1);
        let mut start = ProjectConfig {
            look: Look::Normal,
            ..Default::default()
        };
        start.sound.timbre = Timbre::Glass;
        start.sound.volume = 0.3;
        start.texts.title = "Benim başlığım".to_owned();
        // Game settings that do not fit together must not leak into the result.
        ball_mut(&mut start).ball_radius = 40.0;
        ball_mut(&mut start).blade_length = 600.0;
        assert!(start.validate().is_err());

        let mut motions = HashSet::new();
        let mut rules = HashSet::new();
        let mut seeds = HashSet::new();
        let mut goals = HashSet::new();
        for _ in 0..20_000 {
            let config = shuffled(&start, &mut rng);
            assert_eq!(config.validate(), Ok(()), "{config:?}");
            assert_eq!(config.look, start.look);
            assert_eq!(config.texts, start.texts);
            assert_eq!(config.sound, start.sound);
            motions.insert(format!("{:?}", ball(&config).blade_motion));
            rules.insert(format!("{:?}", ball(&config).spawn_rule));
            goals.insert(ball(&config).goal);
            seeds.insert(config.seed);
        }
        assert_eq!((motions.len(), rules.len(), goals.len()), (4, 4, 8));
        assert!(seeds.len() > 19_900);
    }

    #[test]
    fn steps_reach_both_ends_and_stay_on_the_grid() {
        let mut rng = Rng::new(3);
        let seen: HashSet<_> = (0..1000).map(|_| rng.step(10, 30, 5)).collect();
        assert_eq!(seen, HashSet::from([10, 15, 20, 25, 30]));
    }

    #[test]
    fn each_start_gets_another_lucky_number() {
        let first = fresh(&mut Rng::from_system());
        let second = fresh(&mut Rng::from_system());
        assert_ne!(first.seed, second.seed);
        assert_eq!(first.validate(), Ok(()));
    }
}
