//! Plays a real game with every arm motion and saves frames of it as PNG files. Also measures the
//! frame time during the game.
//!
//! `cargo run --release -p sekans-render --example game_frames [-- folder]`

#[path = "../tests/samples/mod.rs"]
mod samples;

use std::{
    error::Error,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use sekans_config::{GameConfig, Look, ProjectConfig, styles, styles::Value};
use sekans_render::{Effects, FrameReader, FrameRenderer, Gpu, wgpu};
use sekans_sim::{FRAMES_PER_SECOND, Simulation, Snapshot};

const DEFAULT_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../logs/T1.5b/cikti");

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_FOLDER), PathBuf::from);
    fs::create_dir_all(&folder)?;

    let gpu = Gpu::headless()?;
    println!("Adapter: {}", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device.clone(), gpu.queue)?;
    for style in styles::ALL {
        let mut config = ProjectConfig::default();
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        game.arms.change_style(style, game.ball_radius);
        let closing = game.arms.get("duration").and_then(|value| match value {
            Value::Number(seconds) => Some(seconds),
            _ => None,
        });
        renderer.set_texts(&config.texts);
        save_frames(
            &mut renderer,
            &config,
            closing,
            &folder,
            &format!("{style:?}"),
        )?;
        for look in Look::ALL {
            measure(
                &mut renderer,
                &gpu.device,
                &ProjectConfig {
                    look,
                    ..config.clone()
                },
            )?;
        }
    }
    Ok(())
}

fn save_frames(
    renderer: &mut FrameRenderer,
    config: &ProjectConfig,
    closing: Option<f32>,
    folder: &std::path::Path,
    name: &str,
) -> Result<(), Box<dyn Error>> {
    let mut simulation = Simulation::from_config(config).map_err(|errors| format!("{errors:?}"))?;
    let mut effects = Effects::new(config.seed);
    let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
    // Ball counts from which one frame is saved, with closed arms if they can close.
    let mut stages = [("1-az", 30), ("2-orta", 350), ("3-kalabalik", 740)]
        .into_iter()
        .peekable();
    let mut finale_frame = 0;
    let (mut particles, mut most_events) = (Vec::new(), 0);
    while !simulation.is_finished() {
        simulation.snapshot(&mut snapshot);
        effects.advance(&snapshot, &events);
        most_events = most_events.max(events.len());
        events.clear();
        particles.push(effects.particle_count());

        let mut wanted = None;
        if snapshot.finale.is_some() {
            wanted = match finale_frame {
                0 => Some("4-final-basi"),
                63 => Some("5-patlama"),
                72 => Some("6-sonme"),
                150 => Some("7-sonuc"),
                _ => None,
            };
            finale_frame += 1;
        } else if let Some(&(stage, count)) = stages.peek() {
            let closed = closing.is_none_or(|duration| {
                let phase = snapshot.sim_time.rem_euclid(f64::from(duration)) / f64::from(duration);
                (phase - 0.5).abs() < 0.5 / f64::from(FRAMES_PER_SECOND)
            });
            if snapshot.count >= count && closed {
                wanted = Some(stage);
                stages.next();
            }
        }
        if let Some(stage) = wanted {
            for look in Look::ALL {
                renderer.render(&snapshot, &effects, look);
                let file = format!("{look:?}-{name}-{stage}.png").to_lowercase();
                samples::save(&folder.join(file), &renderer.read_rgba()?)?;
            }
            println!(
                "{name} {stage}: second {:.1}, {} balls, {} particles",
                simulation.video_time(),
                snapshot.count,
                effects.particle_count()
            );
        }
        simulation.advance_frame(&mut events);
    }
    let outcome = snapshot.finale.map(|finale| finale.outcome);
    particles.sort_unstable();
    println!(
        "{name}: {outcome:?}, {} balls, {:.1} s; at most {most_events} events per frame, particles: \
         median {}, most {}",
        snapshot.count,
        simulation.video_time(),
        particles[particles.len() / 2],
        particles[particles.len() - 1],
    );
    Ok(())
}

/// Times a whole game: drawing alone, then the simulation, drawing and reading together.
fn measure(
    renderer: &mut FrameRenderer,
    device: &wgpu::Device,
    config: &ProjectConfig,
) -> Result<(), Box<dyn Error>> {
    let mut simulation = Simulation::from_config(config).map_err(|errors| format!("{errors:?}"))?;
    let mut effects = Effects::new(config.seed);
    let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
    let mut reader = FrameReader::new(renderer);
    let mut drawing = Vec::new();
    let start = Instant::now();
    while !simulation.is_finished() {
        simulation.snapshot(&mut snapshot);
        effects.advance(&snapshot, &events);
        events.clear();
        let before = Instant::now();
        renderer.render(&snapshot, &effects, config.look);
        reader.push(renderer)?;
        drawing.push(before.elapsed());
        simulation.advance_frame(&mut events);
    }
    while reader.pop()?.is_some() {}
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let whole = start.elapsed() / drawing.len() as u32;
    let mean = drawing.iter().sum::<Duration>() / drawing.len() as u32;
    drawing.sort();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    println!(
        "    {:?}: {} frames, drawing and reading {:.2} ms (99%: {:.2}), with the simulation {:.2} ms",
        config.look,
        drawing.len(),
        ms(mean),
        ms(drawing[drawing.len() * 99 / 100]),
        ms(whole),
    );
    Ok(())
}
