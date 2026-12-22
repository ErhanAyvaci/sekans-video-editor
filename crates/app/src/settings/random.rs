//! Lucky numbers and the "Rastgele" button.

use std::hash::{BuildHasher as _, RandomState};

use sekans_config::{
    ArmConfig, ProjectConfig, SpawnRule, SqueezeEffect, limits,
    styles::{self, Style},
};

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

/// New game settings from narrow ranges that look good. Texts, sound, look and the condition of the
/// burst stay.
///
/// Most of these videos take 30 to 45 seconds and end with a full circle.
pub fn shuffled(config: &ProjectConfig, rng: &mut Rng) -> ProjectConfig {
    shuffled_from(styles::ALL, config, rng)
}

/// What decides together how long a game takes: more balls take longer, more new balls per hit are
/// faster, and a longer cooldown slows both down.
struct Pace {
    spawn_rule: SpawnRule,
    ball_radius: f32,
    /// Seconds.
    ball_cooldown: f32,
}

const fn pace(spawn_rule: SpawnRule, ball_radius: f32, ball_cooldown: f32) -> Pace {
    Pace {
        spawn_rule,
        ball_radius,
        ball_cooldown,
    }
}

/// Without [`SpawnRule::DoubleTotal`]: it always takes less than 15 seconds.
const PACES: [Pace; 8] = [
    pace(SpawnRule::PlusOne, 10.5, 0.5),
    pace(SpawnRule::PlusOne, 12.0, 0.75),
    pace(SpawnRule::PlusOne, 14.0, 1.4),
    pace(SpawnRule::PlusTwo, 8.0, 0.8),
    pace(SpawnRule::PlusTwo, 9.0, 1.15),
    pace(SpawnRule::PlusTwo, 10.5, 1.5),
    pace(SpawnRule::PlusThree, 8.0, 1.8),
    pace(SpawnRule::PlusThree, 9.0, 2.0),
];
/// The same for arms that squeeze balls and so multiply them in a rhythm of their own.
const SQUEEZING_PACES: [Pace; 3] = [
    pace(SpawnRule::PlusOne, 9.5, 1.7),
    pace(SpawnRule::PlusOne, 10.5, 2.0),
    pace(SpawnRule::PlusOne, 11.5, 2.0),
];

/// The same with a choice of styles of the arms.
pub fn shuffled_from(
    styles: &[&'static Style],
    config: &ProjectConfig,
    rng: &mut Rng,
) -> ProjectConfig {
    let mut config = config.clone();
    config.seed = rng.seed();

    let ball = ball_mut(&mut config);
    let style = rng.pick(styles);
    let paces: &[Pace] = if style.squeezes {
        &SQUEEZING_PACES
    } else {
        &PACES
    };
    let pace = &paces[rng.step(0, paces.len() as u32 - 1, 1) as usize];
    ball.spawn_rule = pace.spawn_rule;
    ball.ball_radius = pace.ball_radius;
    ball.ball_cooldown = pace.ball_cooldown;
    // The arms take room from the balls, so they come first.
    ball.arms = ArmConfig::new(style, ball.ball_radius);
    for setting in ball.arms.style().settings {
        if !setting.lively.is_empty() {
            let value = rng.pick(setting.lively);
            ball.arms.change(setting.id, value, ball.ball_radius);
        }
    }
    ball.squeeze_effect = rng.pick(&SqueezeEffect::ALL);
    // Fills the circle, so that the balls burst out of it, but leaves some room: the finale should
    // not start in a solid block of balls.
    let roomy = fit::most_balls(ball) * 9 / 10;
    let round = roomy / 50 * 50;
    ball.goal = if round >= ball.full_from() {
        round
    } else {
        roomy.max(*limits::GOAL.start())
    };
    ball.max_balls = ball.goal;
    ball.initial_balls = rng.step(1, 3, 1);
    ball.gravity = rng.step(800, 1000, 50) as f32;
    ball.bounce = rng.step(88, 92, 1) as f32 / 100.0;
    ball.max_speed = rng.step(1500, 1700, 100) as f32;
    ball.min_impact_speed = 80.0;
    ball.time_limit = 55.0;
    config
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use sekans_config::{BurstCondition, Look, Timbre};

    use super::*;
    use crate::settings::{ball, trial_style::TRIAL};

    #[test]
    fn shuffled_settings_are_always_valid_and_keep_the_users_style() {
        let mut rng = Rng::new(1);
        let mut start = ProjectConfig {
            look: Look::Normal,
            ..Default::default()
        };
        start.sound.timbre = Timbre::Glass;
        start.sound.volume = 0.3;
        start.sound.hit_volume = 0.2;
        start.sound.milestone_volume = 0.6;
        start.sound.finale_volume = 0.0;
        start.texts.title = "Benim başlığım".to_owned();
        // Game settings that do not fit together must not leak into the result.
        ball_mut(&mut start).burst_condition = BurstCondition::GoalReached;
        ball_mut(&mut start).ball_radius = 40.0;
        ball_mut(&mut start).arms.set("length", 400.0);
        assert!(start.validate().is_err());

        let mut effects = HashSet::new();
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
            let ball = ball(&config);
            assert_eq!(ball.burst_condition, BurstCondition::GoalReached);
            assert!((ball.full_from()..=ball.ball_capacity()).contains(&ball.goal));
            for (setting, value) in ball.arms.iter() {
                let start = ball.arms.start_value(setting, ball.ball_radius);
                let is_lively = setting.lively.contains(&value);
                assert!(is_lively || value == start, "{setting:?}: {value:?}");
            }
            effects.insert(format!("{:?}", ball.squeeze_effect));
            motions.insert(ball.arms.style().id);
            rules.insert(format!("{:?}", ball.spawn_rule));
            goals.insert(ball.goal);
            seeds.insert(config.seed);
        }
        assert_eq!(motions.len(), styles::ALL.len());
        assert_eq!((rules.len(), effects.len()), (3, 2));
        assert!(goals.len() >= 8, "{goals:?}");
        assert!(seeds.len() > 19_900);
    }

    #[test]
    fn a_style_that_is_added_later_is_shuffled_as_well() {
        let mut rng = Rng::new(2);
        let mut seen = HashSet::new();
        for _ in 0..1000 {
            let config = shuffled_from(&[&TRIAL], &ProjectConfig::default(), &mut rng);
            assert_eq!(config.validate(), Ok(()), "{config:?}");
            let arms = &ball(&config).arms;
            seen.insert((arms.count("teeth"), arms.choice("way")));
            // Followed the way that was picked.
            assert_eq!(arms.number("angle"), 45.0);
        }
        assert_eq!(
            seen,
            HashSet::from([(2, "b"), (2, "e"), (9, "b"), (9, "e")])
        );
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
