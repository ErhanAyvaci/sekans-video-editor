//! Measures the physics: `cargo run --release -p sekans-sim --example physics_bench`.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};
use sekans_sim::physics::{Arm, World, WorldSettings};
use sekans_sim::{Arena, Speed};

fn main() {
    let normal = WorldSettings {
        gravity: 900.0,
        bounce: 0.9,
        max_speed: 1600.0,
        max_balls: 1000,
        ball_radius: 9.0,
        hub_radius: 36.0,
        floor: None,
    };
    // The largest sizes at which so many balls are allowed.
    let many = WorldSettings {
        max_balls: 5000,
        ball_radius: 4.19,
        ..normal
    };
    let most = WorldSettings {
        max_balls: 10_000,
        ball_radius: 2.96,
        ..normal
    };
    // Needs the highest step rate.
    let tiny = WorldSettings {
        ball_radius: 2.0,
        max_speed: 2500.0,
        ..most
    };
    let extreme = WorldSettings {
        gravity: 3000.0,
        bounce: 1.0,
        max_speed: 2500.0,
        ..many
    };
    println!("20 simulated seconds each; ms per video frame at 60 FPS");
    measure("1000 balls, defaults", normal, 6, 0.8);
    measure("5000 balls, defaults", many, 6, 0.8);
    measure("10000 balls, defaults", most, 6, 0.8);
    measure("10000 balls, smallest and fastest", tiny, 6, 0.8);
    measure("5000 balls, everything at its limit", extreme, 12, 5.0);
}

fn arms(count: u32, angle: f32) -> Vec<Arm> {
    let [x, y] = Arena::STANDARD.center;
    let arm = |index| {
        let (sin, cos) = (angle + TAU * index as f32 / count as f32).sin_cos();
        Arm {
            ends: [[x, y], [x + 340.0 * cos, y + 340.0 * sin]],
            thickness: 16.0,
        }
    };
    (0..count).map(arm).collect()
}

fn measure(name: &str, settings: WorldSettings, arm_count: u32, arm_speed: f32) {
    let mut world = World::new(settings, &arms(arm_count, 0.0));
    let mut random = ChaCha8Rng::seed_from_u64(1);
    let mut number = || random.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0;
    let Arena { center, radius } = Arena::STANDARD;
    loop {
        let (x, y) = (number(), number());
        if x * x + y * y > 1.0 {
            continue;
        }
        let place = [center[0] + x * radius, center[1] + y * radius];
        if !world.add_ball(place, [number() * 800.0, number() * 800.0]) {
            break;
        }
    }

    let hz = f64::from(world.step_rate().hz());
    let steps = world.step_rate().steps_per_frame(Speed::Normal);
    let mut frames: Vec<Duration> = (0..20 * 60)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..steps {
                let time = (world.tick() + 1) as f64 / hz;
                world.step(&arms(arm_count, (time * f64::from(arm_speed)) as f32));
            }
            start.elapsed()
        })
        .collect();
    let mean = frames.iter().sum::<Duration>() / frames.len() as u32;
    frames.sort();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    println!(
        "{name}: {steps} steps, mean {:.2}, 99% {:.2}, longest {:.2}; {:.3} per step",
        ms(mean),
        ms(frames[frames.len() * 99 / 100]),
        ms(*frames.last().unwrap()),
        ms(mean) / f64::from(steps),
    );
}
