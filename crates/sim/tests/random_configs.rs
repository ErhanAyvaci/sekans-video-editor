//! Short games with random but valid settings. `games::play` checks every frame.

mod games;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};
use sekans_config::{BladeMotion, PressDirection, ProjectConfig, SpawnRule, SqueezeEffect, limits};

use games::{change, play};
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

    fn config(&mut self, motion: BladeMotion, direction: PressDirection) -> ProjectConfig {
        let seed = self.0.next_u64();
        change(seed, |game| {
            (game.blade_motion, game.press_direction) = (motion, direction);
            game.spawn_rule = SpawnRule::ALL[self.0.next_u32() as usize % 4];
            game.ball_radius = self.number(limits::BALL_RADIUS);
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
            game.blade_count = self.count(limits::BLADE_COUNT);
            game.blade_speed = self.number(limits::BLADE_SPEED);
            let shortest = *limits::BLADE_LENGTH.start();
            game.blade_length = self.number(shortest..=game.longest_blade());
            let thinnest = *limits::BLADE_THICKNESS.start();
            game.blade_thickness = self.number(thinnest..=game.thickest_blade());
            game.squeeze_effect = SqueezeEffect::ALL[self.0.next_u32() as usize % 2];
            game.squeeze_duration = self.number(1.0..=4.0);
            game.time_limit = self.number(5.0..=8.0);
        })
    }
}

fn play_many(motion: BladeMotion, direction: PressDirection, seed: u64) {
    let mut dice = Dice(ChaCha8Rng::seed_from_u64(seed));
    for number in 0..60 {
        let config = dice.config(motion, direction);
        assert_eq!(config.validate(), Ok(()));
        // Shown only if the test fails.
        println!("{number}: {config:?}");
        play(&config);
    }
}

#[test]
fn spin_1() {
    play_many(BladeMotion::Spin, PressDirection::FromTop, 1);
}

#[test]
fn spin_2() {
    play_many(BladeMotion::Spin, PressDirection::FromTop, 2);
}

#[test]
fn opposed_1() {
    play_many(BladeMotion::Opposed, PressDirection::FromTop, 3);
}

#[test]
fn opposed_2() {
    play_many(BladeMotion::Opposed, PressDirection::FromTop, 4);
}

#[test]
fn scissors_1() {
    play_many(BladeMotion::Scissors, PressDirection::FromTop, 5);
}

#[test]
fn scissors_2() {
    play_many(BladeMotion::Scissors, PressDirection::FromTop, 6);
}

#[test]
fn press_from_top_1() {
    play_many(BladeMotion::Press, PressDirection::FromTop, 7);
}

#[test]
fn press_from_top_2() {
    play_many(BladeMotion::Press, PressDirection::FromTop, 8);
}

#[test]
fn press_from_sides_1() {
    play_many(BladeMotion::Press, PressDirection::FromSides, 9);
}

#[test]
fn press_from_sides_2() {
    play_many(BladeMotion::Press, PressDirection::FromSides, 10);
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
