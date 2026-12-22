//! Draws the same video over and over and compares every frame, to find rare differences. Takes as
//! long as it is told to, so it only runs on request:
//!
//! `cargo test -p sekans-export --test draw_repeat -- --ignored --nocapture`
//!
//! `SEKANS_REPEAT_SECONDS` (60) and `SEKANS_REPEAT_PAIRS` (1, how many comparisons run at once)
//! change the length and the load. Nothing is encoded.

#[path = "support/compare.rs"]
mod compare;

use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use compare::{Difference, draw_both};
use sekans_config::{
    ArmConfig, BallMultiplierConfig, GameConfig, ProjectConfig, SpawnRule, styles,
};
use sekans_export::{CancelToken, draw_frames};

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |text| text.parse().unwrap())
}

fn hash(rgba: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(rgba);
    hasher.finish()
}

/// Keeps the raw pixels of the first difference for a closer look.
fn save(name: &str, rgba: &[u8]) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, rgba).unwrap();
    println!("  {}", path.display());
}

#[test]
#[ignore = "uzun sürer, elle çalıştırılır"]
fn the_same_config_always_draws_the_same_frames() {
    // The config of the test in `video.rs`.
    let config = &ProjectConfig {
        seed: 5,
        mode: GameConfig::BallMultiplier(BallMultiplierConfig {
            goal: 12,
            max_balls: 12,
            spawn_rule: SpawnRule::PlusThree,
            ball_radius: 20.0,
            arms: ArmConfig::new(styles::ALL[0], 20.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    // Tells which of two different drawings is the odd one.
    let mut reference = Vec::new();
    draw_frames(config, &CancelToken::new(), |rgba| {
        reference.push(hash(rgba));
        Ok(())
    })
    .unwrap();
    let reference = &reference;

    let time = Duration::from_secs(number("SEKANS_REPEAT_SECONDS", 60));
    let pairs = number("SEKANS_REPEAT_PAIRS", 1);
    let started = Instant::now();
    let runs = &AtomicUsize::new(0);
    let found = &Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..pairs {
            scope.spawn(move || {
                while started.elapsed() < time {
                    let run = runs.fetch_add(1, Ordering::Relaxed);
                    let frames = draw_both(config, config, |frame, a, b| {
                        let (odd_a, odd_b) = (
                            hash(a) != reference[frame],
                            a != b && hash(b) != reference[frame],
                        );
                        if a == b && !odd_a {
                            return;
                        }
                        let mut found = found.lock().unwrap();
                        let what = match Difference::of(frame, a, b) {
                            Some(difference) => difference.to_string(),
                            None => format!("kare {frame}: ikisi de ilk çizimden farklı"),
                        };
                        println!("karşılaştırma {run}, {what}; sapan: a {odd_a}, b {odd_b}");
                        if found.is_empty() {
                            save("fark-a.rgba", a);
                            save("fark-b.rgba", b);
                        }
                        found.push(what);
                    });
                    assert_eq!(frames, reference.len());
                }
            });
        }
    });
    let runs = runs.load(Ordering::Relaxed);
    println!(
        "{runs} karşılaştırma, {} kare çifti, {:.0} s, aynı anda {pairs}; farklı çift: {}",
        runs * reference.len(),
        started.elapsed().as_secs_f64(),
        found.lock().unwrap().len()
    );
    assert!(found.lock().unwrap().is_empty());
}
