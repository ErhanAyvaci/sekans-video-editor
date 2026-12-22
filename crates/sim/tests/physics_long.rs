//! Runs of 60 seconds in which no ball may leave the circle, pass through an arm, jump or stop
//! being a number. One test per run, so that they share the processor cores.

mod common;

use common::{Motion, NO_ARMS, NORMAL, PRESS, SCISSORS, Scene, TURNING, WILD, Watch};
use sekans_sim::physics::WorldSettings;

fn minute(settings: &WorldSettings, motion: Motion, balls: usize, seed: u64) {
    watch(60, settings, motion, balls, seed);
}

fn watch(seconds: u32, settings: &WorldSettings, motion: Motion, balls: usize, seed: u64) {
    // Next to the center the scissors leave no room, so there the balls may overlap the arms.
    let roomy = !matches!(motion, Motion::Scissors { .. });
    let mut scene = Scene::new(settings.clone(), motion);
    scene.scatter(balls, settings.max_speed, seed);
    let mut watch = Watch::new(&scene, settings, roomy);
    for _ in 0..seconds * scene.world.step_rate().hz() {
        scene.step();
        watch.check(&scene);
    }
}

/// A ball does not fit between the tips and the circle.
const FAST: Motion = Motion::Turning {
    count: 6,
    speed: 5.0,
    length: 380.0,
    thickness: 6.0,
};
const THICK: Motion = Motion::Turning {
    count: 12,
    speed: -5.0,
    length: 320.0,
    thickness: 40.0,
};

fn without_hub(settings: WorldSettings) -> WorldSettings {
    WorldSettings {
        hub_radius: 0.0,
        floor: None,
        ..settings
    }
}

#[test]
fn defaults_with_1000_balls() {
    minute(&NORMAL, TURNING, 1000, 1);
}

#[test]
fn defaults_with_few_balls() {
    for seed in 2..5 {
        minute(&NORMAL, TURNING, 20, seed);
    }
}

#[test]
fn fastest_arms_and_balls() {
    minute(&WILD, FAST, 200, 1);
}

#[test]
fn fastest_arms_and_1000_balls() {
    watch(8, &WILD, FAST, 1000, 1);
}

#[test]
fn fastest_arms_and_few_balls() {
    for seed in 3..5 {
        minute(&WILD, FAST, 20, seed);
    }
}

#[test]
fn many_thick_arms() {
    minute(&WILD, THICK, 200, 1);
}

#[test]
fn many_thick_arms_and_1000_balls() {
    watch(5, &WILD, THICK, 1000, 1);
}

#[test]
fn no_arms() {
    minute(&without_hub(NORMAL), NO_ARMS, 500, 1);
}

#[test]
fn no_arms_with_1000_balls() {
    watch(15, &without_hub(NORMAL), NO_ARMS, 1000, 2);
}

#[test]
fn no_arms_at_full_speed() {
    minute(&without_hub(WILD), NO_ARMS, 200, 1);
}

#[test]
fn scissors() {
    minute(&NORMAL, SCISSORS, 400, 1);
}

#[test]
fn scissors_at_full_speed() {
    minute(&WILD, SCISSORS, 200, 1);
}

#[test]
fn scissors_with_few_balls() {
    for seed in 2..5 {
        minute(&NORMAL, SCISSORS, 20, seed);
    }
}

#[test]
fn scissors_with_1000_balls() {
    watch(10, &NORMAL, SCISSORS, 1000, 1);
}

#[test]
fn press() {
    minute(&without_hub(NORMAL), PRESS, 400, 1);
}

#[test]
fn press_at_full_speed() {
    minute(&without_hub(WILD), PRESS, 200, 1);
}

#[test]
fn press_with_few_balls() {
    for seed in 2..5 {
        minute(&without_hub(NORMAL), PRESS, 20, seed);
    }
}

#[test]
fn press_with_1000_balls() {
    watch(10, &without_hub(NORMAL), PRESS, 1000, 1);
}

#[test]
fn smallest_and_largest_balls() {
    for (ball_radius, balls) in [(2.0, 30), (4.0, 30), (40.0, 10)] {
        let settings = WorldSettings {
            ball_radius,
            ..WILD
        };
        minute(&settings, FAST, balls, 1);
    }
}
