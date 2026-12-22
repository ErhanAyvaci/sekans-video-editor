//! Writes one real game with three settings of the separate levels as WAV and M4A.
//!
//! `cargo run --release -p sekans-audio --example level_samples -- <output folder>`

#[path = "../tests/support/mod.rs"]
mod support;

use std::error::Error;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;

use sekans_audio::{Score, mix, write_wav};
use sekans_config::{BurstCondition, GameConfig, ProjectConfig, SoundConfig};
use sekans_sim::{EventKind, Simulation, TimedEvent};
use support::{db, part, rms};

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    std::fs::create_dir_all(&folder)?;

    let (seed, events, duration) = (1..500)
        .find_map(|seed| {
            let (events, duration) = play_game(seed)?;
            let reached = events.iter().any(|e| e.event.kind == EventKind::Goal);
            (reached && (15.0..20.0).contains(&duration)).then_some((seed, events, duration))
        })
        .ok_or("Uygun oyun bulunamadı")?;
    println!("seed {seed}, {duration:.3} s, {} olay", events.len());
    for timed in &events {
        if let kind @ (EventKind::Milestone(_) | EventKind::Finale | EventKind::Burst) =
            timed.event.kind
        {
            println!("  {:.3} s {kind:?}", timed.video_time);
        }
    }

    let score = Score::from_events(&events, duration);
    let full = SoundConfig::default();
    let finale_start = duration - f64::from(sekans_sim::FINALE_DURATION);
    for (name, sound) in [
        ("1-hepsi-acik", full.clone()),
        (
            "2-carpma-yuzde-30",
            SoundConfig {
                hit_volume: 0.3,
                ..full.clone()
            },
        ),
        (
            "3-yalniz-final",
            SoundConfig {
                hit_volume: 0.0,
                milestone_volume: 0.0,
                ..full
            },
        ),
    ] {
        let frames = mix(&sound, &score)?;
        let samples = frames.as_flattened().iter();
        let peak = samples.fold(0.0_f32, |a, b| a.max(b.abs()));
        println!(
            "{name}: tepe {:.2} dBFS, oyun {:.1} dBFS, final {:.1} dBFS",
            db(peak.into()),
            db(rms(part(&frames, 0.0, finale_start - 0.1))),
            db(rms(part(&frames, finale_start, duration))),
        );
        let wav = folder.join(format!("{name}.wav"));
        let m4a = folder.join(format!("{name}.m4a"));
        write_wav(&wav, &frames)?;
        let mut arguments: Vec<&OsStr> = Vec::new();
        arguments.extend(["-hide_banner", "-v", "error", "-y", "-i"].map(OsStr::new));
        arguments.push(wav.as_os_str());
        arguments
            .extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(OsStr::new));
        arguments.push(m4a.as_os_str());
        if !Command::new("ffmpeg").args(arguments).status()?.success() {
            return Err(format!("{name}.m4a üretilemedi").into());
        }
    }
    Ok(())
}

fn play_game(seed: u64) -> Option<(Vec<TimedEvent>, f64)> {
    let mut config = ProjectConfig {
        seed,
        ..ProjectConfig::default()
    };
    let GameConfig::BallMultiplier(game) = &mut config.mode;
    game.goal = 300;
    game.burst_condition = BurstCondition::GoalReached;
    let mut simulation = Simulation::from_config(&config).ok()?;
    let mut events = Vec::new();
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
    }
    Some((events, simulation.video_time()))
}
