//! Hand-made snapshots for tests and examples, until the simulation can provide them.

// Every test and example that includes this module uses another part of it.
#![allow(dead_code)]

use std::{error::Error, f32::consts::TAU, fs::File, io::BufWriter, path::Path};

use sekans_render::{Effects, FRAME_HEIGHT, FRAME_WIDTH};
use sekans_sim::{
    Arena, Arm, Ball, EventKind, FINALE_BURST_AT, FRAMES_PER_SECOND, Finale, Material, Outcome,
    Part, Shape, SimEvent, Snapshot, TimedEvent,
};

pub const STEPS_PER_SECOND: u64 = 240;
/// Step of the snapshots made here.
pub const TICK: u64 = 2400;

/// A mostly settled arena: balls lie at the bottom, some are in the air.
pub fn arena(ball_count: usize, ball_radius: f32, arm_count: u32) -> Snapshot {
    let arms = star(arm_count, 0.26);
    let mut snapshot = Snapshot {
        tick: TICK,
        sim_time: TICK as f64 / STEPS_PER_SECOND as f64,
        ball_radius,
        balls: balls(ball_count, ball_radius, &arms),
        hub_radius: HUB_RADIUS,
        count: ball_count as u32,
        goal: 1000,
        ..Snapshot::default()
    };
    set_arms(&mut snapshot, arms);
    snapshot
}

/// Neon tubes on these places, and the hub if there is one.
pub fn set_arms(snapshot: &mut Snapshot, arms: Vec<Arm>) {
    snapshot.parts = arms
        .iter()
        .map(|arm| Part::bar(arm.ends, arm.thickness, Material::Neon))
        .collect();
    if snapshot.hub_radius > 0.0 {
        snapshot.parts.push(Part {
            shape: Shape::Disc {
                center: snapshot.arena.center,
                radius: snapshot.hub_radius,
            },
            material: Material::Hub,
            pressure: 0.0,
        });
    }
    snapshot.arms = arms;
}

const HUB_RADIUS: f32 = 28.0;

/// Evenly spread arms from the center, 290 long and 16 wide.
pub fn star(count: u32, angle: f32) -> Vec<Arm> {
    let arm = |index| {
        let angle = angle + TAU * index as f32 / count as f32;
        Arm {
            ends: [Arena::STANDARD.center, at(282.0, angle)],
            thickness: 16.0,
        }
    };
    (0..count).map(arm).collect()
}

/// Collisions of every kind and strength during the last quarter of a second.
pub fn hits() -> (Snapshot, Effects) {
    let snapshot = arena(34, 18.0, 6);
    let events: Vec<TimedEvent> = (0..30)
        .map(|index| {
            let angle = index as f32 * 2.4;
            let (kind, distance) = match index % 5 {
                0 | 1 => (EventKind::WallHit, 400.0),
                2 => (EventKind::Spawn, 370.0),
                3 => (EventKind::BladeHit, 220.0),
                _ => (EventKind::BallHit, 320.0),
            };
            let intensity = 0.4 + 0.6 * (index % 7) as f32 / 6.0;
            event(TICK - 60 + 2 * index, kind, at(distance, angle), intensity)
        })
        .collect();
    let mut effects = Effects::new(7);
    effects.advance(&snapshot, &events);
    (snapshot, effects)
}

/// The finale some video frames after its burst.
pub fn burst(frames: u32, ball_count: usize, ball_radius: f32) -> (Snapshot, Effects) {
    let passed = frames as f32 / FRAMES_PER_SECOND as f32;
    let mut snapshot = arena(ball_count, ball_radius, 6);
    // The balls have started to fly apart.
    for ball in &mut snapshot.balls {
        let [x, y] = [0, 1].map(|axis| ball.center[axis] - Arena::STANDARD.center[axis]);
        let distance = x.hypot(y).max(1.0);
        let moved = distance + 1400.0 * passed * (0.4 + 0.6 * distance / 400.0);
        ball.center = [540.0 + x / distance * moved, 800.0 + y / distance * moved];
    }
    snapshot.finale = Some(Finale {
        outcome: Outcome::GoalReached,
        bursts: true,
        count: 1000,
        elapsed: FINALE_BURST_AT + passed,
    });
    let steps = u64::from(frames) * STEPS_PER_SECOND / u64::from(FRAMES_PER_SECOND);
    let center = Arena::STANDARD.center;
    let mut effects = Effects::new(7);
    effects.advance(
        &snapshot,
        &[event(TICK - steps, EventKind::Burst, center, 1.0)],
    );
    (snapshot, effects)
}

pub fn event(tick: u64, kind: EventKind, position: [f32; 2], intensity: f32) -> TimedEvent {
    TimedEvent {
        video_time: tick as f64 / STEPS_PER_SECOND as f64,
        event: SimEvent {
            tick,
            kind,
            position,
            intensity,
            count: 1,
        },
    }
}

fn at(distance: f32, angle: f32) -> [f32; 2] {
    let [x, y] = Arena::STANDARD.center;
    [x + distance * angle.cos(), y + distance * angle.sin()]
}

/// Drops balls at random places and pushes overlapping ones apart, from the arms and from the
/// wall. Good enough to look like a real arena.
fn balls(count: usize, radius: f32, arms: &[Arm]) -> Vec<Ball> {
    let mut state = 12_345_u32;
    let mut random = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1 << 24) as f32
    };
    let limit = 400.0 - radius;
    let mut centers: Vec<[f32; 2]> = (0..count)
        .map(|_| {
            let (height, angle) = (random(), random() * TAU);
            let [x, y] = at(limit * random().sqrt(), angle);
            // More of them near the bottom.
            [x, y + (1140.0 - y).max(0.0) * 0.5 * height]
        })
        .collect();
    for _ in 0..200 {
        for (a, b) in close_pairs(&centers, 2.0 * radius) {
            let [dx, dy] = [0, 1].map(|axis| centers[b][axis] - centers[a][axis]);
            let gap = dx.hypot(dy);
            if gap < 2.0 * radius {
                let push = (2.0 * radius - gap) / 2.0 / gap.max(0.01);
                centers[a] = [centers[a][0] - dx * push, centers[a][1] - dy * push];
                centers[b] = [centers[b][0] + dx * push, centers[b][1] + dy * push];
            }
        }
        for center in &mut centers {
            keep_inside(center, limit, radius, arms);
        }
    }
    centers
        .into_iter()
        .enumerate()
        .map(|(index, center)| {
            let generation = (index as f32 + 1.0).log2() as u32 + index as u32 % 3;
            Ball::new(center, generation)
        })
        .collect()
}

/// Every pair that is closer than `reach`, and some that are not.
fn close_pairs(centers: &[[f32; 2]], reach: f32) -> Vec<(usize, usize)> {
    let cell = |[x, y]: [f32; 2]| ((x / reach) as usize, (y / reach) as usize);
    let columns = (1080.0 / reach) as usize + 2;
    let rows = (1920.0 / reach) as usize + 2;
    let mut cells = vec![Vec::new(); columns * rows];
    for (index, &center) in centers.iter().enumerate() {
        let (column, row) = cell(center);
        cells[row * columns + column].push(index);
    }
    let mut pairs = Vec::new();
    for (a, &center) in centers.iter().enumerate() {
        let (column, row) = cell(center);
        for row in row.saturating_sub(1)..=row + 1 {
            for column in column.saturating_sub(1)..=column + 1 {
                let others = cells.get(row * columns + column).into_iter().flatten();
                pairs.extend(others.filter(|&&b| b > a).map(|&b| (a, b)));
            }
        }
    }
    pairs
}

fn keep_inside(center: &mut [f32; 2], limit: f32, radius: f32, arms: &[Arm]) {
    let [mut x, mut y] = [center[0] - 540.0, center[1] - 800.0];
    for arm in arms {
        // All of them start at the center.
        let [ex, ey] = [arm.ends[1][0] - 540.0, arm.ends[1][1] - 800.0];
        let share = ((x * ex + y * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        let [dx, dy] = [x - share * ex, y - share * ey];
        let gap = dx.hypot(dy).max(0.01);
        let wanted = radius + arm.thickness / 2.0;
        if gap < wanted {
            x += dx / gap * (wanted - gap);
            y += dy / gap * (wanted - gap);
        }
    }
    let distance = x.hypot(y).max(0.01);
    let wanted = distance.clamp(HUB_RADIUS + radius, limit);
    *center = [540.0 + x / distance * wanted, 800.0 + y / distance * wanted];
}

/// Writes a frame as a PNG file.
pub fn save(path: &Path, pixels: &[u8]) -> Result<(), Box<dyn Error>> {
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(path)?),
        FRAME_WIDTH,
        FRAME_HEIGHT,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}
