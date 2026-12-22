//! Plays a real game with the press and saves four moments of one stroke next to each other: open,
//! coming closer, pressing and drawing back. Also saves both squeeze effects and the pictures of
//! extreme settings.
//!
//! `cargo run --release -p sekans-render --example press_frames -- folder [balls]`

#[path = "../tests/samples/mod.rs"]
mod samples;

use std::{
    error::Error,
    fs::{self, File},
    io::BufWriter,
    path::{Path, PathBuf},
};

use sekans_config::{GameConfig, Look, ProjectConfig, SqueezeEffect, styles};
use sekans_render::{Effects, FRAME_WIDTH, FrameRenderer, Gpu};
use sekans_sim::{Simulation, Snapshot};

/// Part of the frame that is shown: left, top, width and height.
const ARENA: [usize; 4] = [55, 180, 970, 1250];

type Pictures = Vec<Vec<u8>>;
/// Whether to take a snapshot, given how far the press was closed one frame before.
type Wanted<'a> = dyn Fn(&Snapshot, f32) -> bool + 'a;

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(std::env::args_os().nth(1).ok_or("folder is missing")?);
    // The stroke that is shown starts with at least this many balls.
    let balls = match std::env::args().nth(2) {
        Some(text) => text.parse()?,
        None => 200,
    };
    fs::create_dir_all(&folder)?;
    let gpu = Gpu::headless()?;
    println!("Adapter: {}", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue)?;

    whole_games(&mut renderer, &folder)?;
    neon_arms(&mut renderer, &folder)?;
    for (direction, name) in [("from_top", "yukaridan"), ("from_sides", "yandan")] {
        let config = press(direction, |_| {});
        let moments = stroke(&config, balls)?;
        for look in Look::ALL {
            let pictures = draw(&mut renderer, &config, &moments, look)?;
            let look = format!("{look:?}").to_lowercase();
            strip(
                &folder.join(format!("pres-{name}-{look}.png")),
                &pictures,
                ARENA,
            )?;
            for (moment, picture) in pictures.iter().enumerate() {
                let file = format!("tam-{name}-{look}-{}.png", moment + 1);
                samples::save(&folder.join(file), picture)?;
            }
        }
        for (squeeze, effect) in [
            (SqueezeEffect::Squash, "ezilme"),
            (SqueezeEffect::Swell, "sisme"),
        ] {
            let config = press(direction, |game| game.squeeze_effect = squeeze);
            let moments = squeezing(&config, 300)?;
            for look in Look::ALL {
                let pictures = draw(&mut renderer, &config, &moments, look)?;
                let file = format!("{effect}-{name}-{look:?}.png").to_lowercase();
                // Around the place where the faces meet.
                let part = if direction == "from_top" {
                    [280, 860, 520, 340]
                } else {
                    [380, 760, 320, 420]
                };
                strip(&folder.join(file), &pictures, part)?;
            }
        }
        for (name_of, length, thickness, ball_radius) in [
            ("en-ince-kisa", 60.0, 6.0, 9.0),
            ("en-kalin-kisa", 60.0, 60.0, 9.0),
            ("en-ince-uzun", 742.0, 6.0, 9.0),
            ("en-kalin-uzun", 742.0, 60.0, 9.0),
            ("top-2px", 400.0, 44.0, 2.0),
            ("top-40px", 400.0, 44.0, 40.0),
        ] {
            let mut config = press(direction, |game| {
                game.ball_radius = ball_radius;
                game.max_balls = game.max_balls.min(if ball_radius > 20.0 { 30 } else { 60 });
                game.goal = game.goal.min(if ball_radius > 20.0 { 30 } else { 60 });
            });
            let GameConfig::BallMultiplier(game) = &mut config.mode;
            let mut arms = game.arms.clone();
            arms.renew(styles::BALL_RADIUS, ball_radius);
            arms.set("length", length);
            for setting in arms.style().settings {
                if setting.id == "length"
                    && let Some(most) = arms.most(setting, ball_radius)
                {
                    arms.set("length", length.min(most.value));
                }
            }
            arms.set("thickness", thickness);
            game.arms = arms;
            let moments = stroke(&config, 1)?;
            let pictures = Look::ALL
                .into_iter()
                .map(|look| draw(&mut renderer, &config, &moments, look))
                .collect::<Result<Vec<_>, _>>()?
                .concat();
            strip(
                &folder.join(format!("uc-{name}-{name_of}.png")),
                &pictures,
                ARENA,
            )?;
        }
    }
    Ok(())
}

/// The crowded circle just before the end, and calm finales with the goal and without it.
fn whole_games(renderer: &mut FrameRenderer, folder: &Path) -> Result<(), Box<dyn Error>> {
    for (direction, name) in [("from_top", "yukaridan"), ("from_sides", "yandan")] {
        for (seconds, ending) in [(None, "hedef"), (Some(9.0), "sure")] {
            let config = press(direction, |game| {
                game.time_limit = seconds.unwrap_or(game.time_limit);
            });
            let moments = moments(
                &config,
                &[
                    &|now, before| {
                        now.finale.is_some() || (now.count >= 930 && pressure(now) < before)
                    },
                    &|now, _| now.finale.is_some_and(|finale| finale.elapsed > 2.4),
                ],
            )?;
            for (snapshot, _) in &moments {
                println!(
                    "{name} {ending}: {} balls of {} px, finale {:?}",
                    snapshot.count, snapshot.ball_radius, snapshot.finale
                );
            }
            for look in Look::ALL {
                let pictures = draw(renderer, &config, &moments, look)?;
                let file = format!("oyun-{name}-{ending}-{look:?}.png").to_lowercase();
                strip(&folder.join(file), &pictures, ARENA)?;
            }
        }
    }
    Ok(())
}

/// Balloons between neon arms.
fn neon_arms(renderer: &mut FrameRenderer, folder: &Path) -> Result<(), Box<dyn Error>> {
    for id in ["scissors", "opposed"] {
        let mut config = ProjectConfig::default();
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        let style = styles::find(id).ok_or("unknown style")?;
        game.arms.change_style(style, game.ball_radius);
        game.squeeze_effect = SqueezeEffect::Swell;
        let swollen = |now: &Snapshot| {
            let balloons = now.balls.iter().filter(|ball| ball.scale > 1.6);
            now.count >= 200 && balloons.count() >= 3
        };
        let later = std::cell::Cell::new(0);
        let moments = moments(
            &config,
            &[
                &|now, _| swollen(now),
                &|_, _| later.replace(later.get() + 1) == 5,
                &|_, _| later.replace(later.get() + 1) == 12,
            ],
        )?;
        for look in Look::ALL {
            let pictures = draw(renderer, &config, &moments, look)?;
            let file = format!("sisme-{id}-{look:?}.png").to_lowercase();
            strip(&folder.join(file), &pictures, ARENA)?;
        }
    }
    Ok(())
}

fn press(
    direction: &'static str,
    change: impl FnOnce(&mut sekans_config::BallMultiplierConfig),
) -> ProjectConfig {
    let mut config = ProjectConfig::default();
    let GameConfig::BallMultiplier(game) = &mut config.mode;
    let press = styles::ALL.iter().find(|style| style.id == "press");
    game.arms
        .change_style(press.expect("the press exists"), game.ball_radius);
    game.arms.change("direction", direction, game.ball_radius);
    change(game);
    config
}

/// How far the press is closed.
fn pressure(snapshot: &Snapshot) -> f32 {
    let pressures = snapshot.parts.iter().map(|part| part.pressure);
    pressures.fold(0.0, f32::max)
}

/// Every frame that `wanted` asks for, one after the other.
fn moments(
    config: &ProjectConfig,
    wanted: &[&Wanted<'_>],
) -> Result<Vec<(Snapshot, Effects)>, Box<dyn Error>> {
    let mut simulation = Simulation::from_config(config).map_err(|errors| format!("{errors:?}"))?;
    let mut effects = Effects::new(config.seed);
    let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
    let mut found = Vec::new();
    let mut before = 0.0;
    while found.len() < wanted.len() && !simulation.is_finished() {
        simulation.snapshot(&mut snapshot);
        effects.advance(&snapshot, &events);
        events.clear();
        if wanted[found.len()](&snapshot, before) {
            found.push((snapshot.clone(), effects.clone()));
        }
        before = pressure(&snapshot);
        simulation.advance_frame(&mut events);
    }
    Ok(found)
}

fn stroke(config: &ProjectConfig, count: u32) -> Result<Vec<(Snapshot, Effects)>, Box<dyn Error>> {
    moments(
        config,
        &[
            &|now, _| now.count >= count && pressure(now) == 0.0,
            &|now, before| pressure(now) >= 0.62 && before < 0.62,
            &|now, before| pressure(now) == 1.0 && before == 1.0,
            &|now, before| pressure(now) <= 0.55 && before > 0.55,
        ],
    )
}

fn squeezing(
    config: &ProjectConfig,
    count: u32,
) -> Result<Vec<(Snapshot, Effects)>, Box<dyn Error>> {
    moments(
        config,
        &[
            &|now, before| now.count >= count && pressure(now) >= 0.9 && before < 0.9,
            &|now, before| pressure(now) >= 0.955 && before < 0.955,
            &|now, before| pressure(now) >= 0.985 && before < 0.985,
            &|now, before| pressure(now) <= 0.9 && before > 0.9,
            &|now, before| pressure(now) <= 0.7 && before > 0.7,
        ],
    )
}

fn draw(
    renderer: &mut FrameRenderer,
    config: &ProjectConfig,
    moments: &[(Snapshot, Effects)],
    look: Look,
) -> Result<Pictures, Box<dyn Error>> {
    renderer.set_texts(&config.texts);
    moments
        .iter()
        .map(|(snapshot, effects)| {
            renderer.render(snapshot, effects, look);
            Ok(renderer.read_rgba()?)
        })
        .collect()
}

/// The same part of every picture, next to each other.
fn strip(
    path: &Path,
    pictures: &[Vec<u8>],
    [left, top, width, height]: [usize; 4],
) -> Result<(), Box<dyn Error>> {
    let mut pixels = Vec::with_capacity(pictures.len() * width * height * 4);
    for y in top..top + height {
        for picture in pictures {
            let start = (y * FRAME_WIDTH as usize + left) * 4;
            pixels.extend(&picture[start..start + width * 4]);
        }
    }
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(path)?),
        (pictures.len() * width) as u32,
        height as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
