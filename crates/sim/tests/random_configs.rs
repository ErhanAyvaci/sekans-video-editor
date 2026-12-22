//! Short games with random but valid settings. `games::play` checks every frame.

mod games;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};
use sekans_config::styles::{Kind, Value};
use sekans_config::{ArmConfig, BurstCondition, ProjectConfig, SpawnRule, SqueezeEffect, limits};

use games::{change, motions, play};
use std::ops::RangeInclusive;

struct Dice(ChaCha8Rng);

impl Dice {
    /// In 0.0..=1.0, and often exactly at one of the ends, where most trouble is.
    fn share(&mut self) -> f32 {
        match self.0.next_u32() % 8 {
            0 => 0.0,
            1 => 1.0,
            _ => self.0.next_u32() as f32 / u32::MAX as f32,
        }
    }

    fn number(&mut self, range: RangeInclusive<f32>) -> f32 {
        let (low, high) = (*range.start(), *range.end());
        (low + (high - low) * self.share()).clamp(low, high)
    }

    fn count(&mut self, range: RangeInclusive<u32>) -> u32 {
        let (low, high) = (*range.start(), *range.end());
        // Small numbers are as interesting as large ones.
        let share = self.share().powi(2);
        (low + ((high - low) as f32 * share) as u32).min(high)
    }

    fn config(&mut self, arms: &ArmConfig) -> ProjectConfig {
        let seed = self.0.next_u64();
        change(seed, |game| {
            game.spawn_rule = SpawnRule::ALL[self.0.next_u32() as usize % 4];
            game.ball_radius = self.number(limits::BALL_RADIUS);
            game.arms = arms.clone();
            let capacity = game.ball_capacity();
            // Larger numbers only take longer; the last test has them.
            game.max_balls = self.count(10..=capacity.min(1500));
            game.goal = self.count(10..=game.max_balls);
            game.initial_balls = self.count(1..=(game.goal - 1).min(50));
            game.gravity = self.number(limits::GRAVITY);
            game.bounce = self.number(limits::BOUNCE);
            game.max_speed = self.number(limits::MAX_SPEED);
            game.min_impact_speed = self.number(limits::MIN_IMPACT_SPEED);
            game.ball_cooldown = self.number(limits::BALL_COOLDOWN);
            for (setting, _) in arms.iter() {
                let value = match &setting.kind {
                    Kind::Count(range) => Value::Count(self.count(range.clone())),
                    Kind::Number(..) => {
                        let range = game.arms.number_range(setting, game.ball_radius).unwrap();
                        // Long rounds would only make the short games boring.
                        let is_time = setting.id == "duration";
                        Value::Number(self.number(if is_time { 1.0..=4.0 } else { range }))
                    }
                    // Each choice has games of its own.
                    Kind::Choice(_) => continue,
                };
                game.arms.set(setting.id, value);
            }
            // Large arms leave less room.
            game.max_balls = game.max_balls.min(game.ball_capacity());
            game.goal = game.goal.min(game.max_balls);
            game.squeeze_effect = SqueezeEffect::ALL[self.0.next_u32() as usize % 2];
            game.burst_condition = BurstCondition::ALL[seed as usize % 2];
            game.time_limit = self.number(5.0..=8.0);
        })
    }
}

fn play_many(arms: &ArmConfig, seed: u64) {
    let mut dice = Dice(ChaCha8Rng::seed_from_u64(seed));
    for number in 0..60 {
        let config = dice.config(arms);
        assert_eq!(config.validate(), Ok(()));
        // Shown only if the test fails.
        println!("{number}: {config:?}");
        play(&config);
    }
}

#[test]
fn random_games_with_every_motion() {
    std::thread::scope(|scope| {
        for (number, arms) in motions().enumerate() {
            for part in 1..=2 {
                let arms = arms.clone();
                scope.spawn(move || play_many(&arms, 2 * number as u64 + part));
            }
        }
    });
}

#[test]
fn the_most_balls() {
    let record = play(&change(1, |game| {
        game.ball_radius = 4.0;
        game.max_balls = 5000;
        game.goal = 5000;
        game.spawn_rule = SpawnRule::PlusThree;
        game.time_limit = 15.0;
    }));
    assert!(record.count > 2000, "{}", record.count);
}

#[test]
fn more_than_5000_tiny_balls() {
    let record = play(&change(1, |game| {
        game.ball_radius = 2.0;
        game.max_balls = 10_000;
        game.goal = 10_000;
        game.initial_balls = 50;
        game.spawn_rule = SpawnRule::DoubleTotal;
        // Slow balls need fewer steps.
        game.max_speed = 700.0;
        game.time_limit = 25.0;
    }));
    assert_eq!(record.count, 10_000);
}
