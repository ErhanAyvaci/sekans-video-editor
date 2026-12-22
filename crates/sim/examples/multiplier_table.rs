//! Plays every motion with every rule and prints how far the games come:
//! `cargo run --release -p sekans-sim --example multiplier_table`.

use std::time::{Duration, Instant};

use sekans_config::{BladeMotion, GameConfig, PressDirection, ProjectConfig, SpawnRule};
use sekans_sim::{EventKind, RunStatus, Simulation};

fn main() {
    println!(
        "motion     rule         seed  balls  second  events  frame ms: mean    99%  longest  last second"
    );
    for (motion, direction, name) in [
        (BladeMotion::Spin, PressDirection::FromTop, "Spin"),
        (BladeMotion::Opposed, PressDirection::FromTop, "Opposed"),
        (BladeMotion::Scissors, PressDirection::FromTop, "Scissors"),
        (BladeMotion::Press, PressDirection::FromTop, "Top press"),
        (BladeMotion::Press, PressDirection::FromSides, "Side press"),
    ] {
        for rule in SpawnRule::ALL {
            for seed in 1..=5 {
                let mut config = ProjectConfig {
                    seed,
                    ..ProjectConfig::default()
                };
                let GameConfig::BallMultiplier(game) = &mut config.mode;
                (game.blade_motion, game.press_direction) = (motion, direction);
                game.blade_length = game.default_blade_length();
                game.blade_thickness = game.default_blade_thickness();
                game.spawn_rule = rule;
                play(&config, name, &format!("{rule:?}"));
            }
        }
    }
}

fn play(config: &ProjectConfig, motion: &str, rule: &str) {
    let mut simulation = Simulation::from_config(config).expect("a valid config");
    let mut events = Vec::new();
    let mut frames: Vec<Duration> = Vec::new();
    while !simulation.is_finished() {
        let start = Instant::now();
        simulation.advance_frame(&mut events);
        if simulation.status() == RunStatus::Running {
            frames.push(start.elapsed());
        }
    }
    let finale = events
        .iter()
        .find(|timed| timed.event.kind == EventKind::Finale)
        .expect("every game ends");
    // Median of the most crowded second, which other programs on the computer hardly disturb.
    let mut last = frames[frames.len() - 60..].to_vec();
    last.sort();
    let mean = frames.iter().sum::<Duration>() / frames.len() as u32;
    frames.sort();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    println!(
        "{motion:<10} {rule:<12} {:>4} {:>6} {:>7.1} {:>7} {:>15.2} {:>6.2} {:>8.2} {:>12.2}",
        config.seed,
        finale.event.count,
        finale.video_time,
        events.len(),
        ms(mean),
        ms(frames[frames.len() * 99 / 100]),
        ms(frames[frames.len() - 1]),
        ms(last[30]),
    );
}
