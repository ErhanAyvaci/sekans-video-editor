//! Draws on the real graphics device and checks the pixels that come back.

mod samples;

use std::{
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use sekans_config::Look;
use sekans_render::{
    Effects, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, Gpu, RenderError, wgpu,
};
use sekans_sim::{Arena, Ball, Blades, Snapshot};

/// Colors of the Normal look, which shows them unchanged.
const FLOOR: [u8; 3] = [0x28, 0x31, 0x47];
const BACKGROUND: [u8; 3] = [0x1B, 0x21, 0x30];
const BLUE: [u8; 3] = [0x3D, 0x7B, 0xFF];
const YELLOW: [u8; 3] = [0xFF, 0xC5, 0x31];
const ORANGE: [u8; 3] = [0xFF, 0x6A, 0x3D];

/// Returns `None` when the machine has no graphics adapter; any other failure is a real error.
fn gpu(test: &str) -> Option<Gpu> {
    let gpu = match Gpu::headless() {
        Ok(gpu) => gpu,
        Err(RenderError::NoAdapter(error)) => {
            // Written directly because the test harness hides `eprintln!` of passing tests.
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED {test}: no GPU adapter ({error})"
            );
            return None;
        }
        Err(error) => panic!("{error}"),
    };
    println!("Adapter: {}", gpu.description());
    Some(gpu)
}

struct Canvas(FrameRenderer);

impl Canvas {
    fn new(test: &str) -> Option<Self> {
        let gpu = gpu(test)?;
        Some(Self(FrameRenderer::new(gpu.device, gpu.queue).unwrap()))
    }

    fn draw_with(&mut self, snapshot: &Snapshot, effects: &Effects, look: Look) -> Frame {
        self.0.render(snapshot, effects, look);
        let pixels = self.0.read_rgba().unwrap();
        assert_eq!(pixels.len(), FRAME_BYTES);
        Frame(pixels)
    }

    fn draw(&mut self, snapshot: &Snapshot, look: Look) -> Frame {
        self.draw_with(snapshot, &Effects::new(0), look)
    }
}

#[derive(PartialEq)]
struct Frame(Vec<u8>);

impl Frame {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let start = ((y * FRAME_WIDTH + x) * 4) as usize;
        assert_eq!(self.0[start + 3], 255, "pixel ({x}, {y}) is transparent");
        self.0[start..start + 3].try_into().unwrap()
    }

    #[track_caller]
    fn assert_near(&self, x: u32, y: u32, color: [u8; 3], tolerance: u8) {
        let actual = self.at(x, y);
        let close = actual
            .iter()
            .zip(color)
            .all(|(&a, b)| a.abs_diff(b) <= tolerance);
        assert!(close, "pixel ({x}, {y}) is {actual:?}, not {color:?}");
    }
}

fn pixels() -> impl Iterator<Item = (u32, u32)> {
    (0..FRAME_HEIGHT).flat_map(|y| (0..FRAME_WIDTH).map(move |x| (x, y)))
}

/// Distance of the middle of a pixel from a point.
fn distance(x: u32, y: u32, [px, py]: [f32; 2]) -> f32 {
    (x as f32 + 0.5 - px).hypot(y as f32 + 0.5 - py)
}

fn ball(x: f32, y: f32, generation: u32) -> Ball {
    Ball {
        center: [x, y],
        generation,
    }
}

fn balls_only(ball_radius: f32, balls: Vec<Ball>) -> Snapshot {
    Snapshot {
        ball_radius,
        balls,
        ..Snapshot::default()
    }
}

fn luminance([r, g, b]: [u8; 3]) -> f32 {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
}

fn linear(value: u8) -> f32 {
    (f32::from(value) / 255.0).powf(2.2)
}

#[test]
fn ring_blades_and_hub_are_in_place() {
    let Some(mut canvas) = Canvas::new("ring_blades_and_hub_are_in_place") else {
        return;
    };
    let mut snapshot = samples::arena(0, 18.0, 3);
    snapshot.blades.angle = 0.0;
    let frame = canvas.draw(&snapshot, Look::Normal);

    // The ring starts at the arena radius of 400 and is 14 pixels wide.
    for (x, y, dx, dy) in [
        (540, 400, 0, 1),
        (540, 1199, 0, -1),
        (140, 800, 1, 0),
        (939, 800, -1, 0),
    ] {
        let along = |steps: i32| (x + dx * steps, y + dy * steps);
        let get = |steps| {
            let (x, y) = along(steps);
            luminance(frame.at(x as u32, y as u32))
        };
        assert!(get(1) < 60.0, "inside at ({x}, {y}): {}", get(1));
        assert!(get(-2) > 200.0 && get(-12) > 200.0, "ring at ({x}, {y})");
        assert!(get(-15) < 60.0, "outside at ({x}, {y}): {}", get(-15));
    }
    frame.assert_near(540, 430, FLOOR, 1);
    frame.assert_near(540, 800, ORANGE, 3);

    // Arms at 0, 120 and 240 degrees clockwise, 290 long and 16 wide.
    frame.assert_near(700, 800, BLUE, 6);
    frame.assert_near(827, 800, BLUE, 12);
    frame.assert_near(833, 800, FLOOR, 1);
    frame.assert_near(700, 788, FLOOR, 1);
    frame.assert_near(540 - 80, 800 + 139, BLUE, 12);
    frame.assert_near(540 - 80, 800 - 139, BLUE, 12);
    frame.assert_near(540 + 80, 800 + 139, FLOOR, 1);

    // Neon: bright tubes on the same places, blue blades, darkness far away.
    let frame = canvas.draw(&snapshot, Look::Neon);
    assert!(luminance(frame.at(540, 393)) > 240.0);
    let [r, _, b] = frame.at(700, 794);
    assert!(b > 240 && r < 150, "the edge of a blade is blue");
    assert!(luminance(frame.at(540, 1850)) < 8.0);
}

#[test]
fn balls_have_the_right_place_size_and_color() {
    let Some(mut canvas) = Canvas::new("balls_have_the_right_place_size_and_color") else {
        return;
    };
    for radius in [4.0, 9.4, 40.0] {
        let balls = vec![ball(400.0, 700.0, 0), ball(651.3, 905.8, 5)];
        let snapshot = balls_only(radius, balls);
        let empty = canvas.draw(&balls_only(radius, Vec::new()), Look::Normal);
        let frame = canvas.draw(&snapshot, Look::Normal);
        for (ball, color) in snapshot.balls.iter().zip([YELLOW, ORANGE]) {
            let [cx, cy] = ball.center;
            frame.assert_near(cx as u32, cy as u32, color, 12);

            // Brighter pixels than the empty floor: shadows only darken.
            let (mut area, mut sum_x, mut sum_y) = (0.0, 0.0, 0.0);
            for (x, y) in pixels().filter(|&(x, y)| distance(x, y, ball.center) < radius + 20.0) {
                if luminance(frame.at(x, y)) > luminance(empty.at(x, y)) + 25.0 {
                    area += 1.0;
                    sum_x += x as f32 + 0.5;
                    sum_y += y as f32 + 0.5;
                }
            }
            let (x, y) = (sum_x / area, sum_y / area);
            assert!((x - cx).abs() < 0.25 && (y - cy).abs() < 0.25, "{x}, {y}");
            let measured = (area / std::f32::consts::PI).sqrt();
            assert!((measured - radius).abs() < 0.5, "{radius}: {measured}");
        }

        let neon = canvas.draw(&snapshot, Look::Neon);
        for ball in &snapshot.balls {
            let [x, y] = ball.center.map(|value| value as u32);
            assert!(luminance(neon.at(x, y)) > 200.0, "hot core of {radius}");
        }
    }
}

#[test]
fn edges_are_smooth() {
    let Some(mut canvas) = Canvas::new("edges_are_smooth") else {
        return;
    };
    // The inner edge of the ring cuts the pixel at x = 940 in half.
    let snapshot = Snapshot {
        arena: Arena {
            center: [540.5, 800.5],
            radius: 400.0,
        },
        ..Snapshot::default()
    };
    let frame = canvas.draw(&snapshot, Look::Normal);
    let [inside, edge, ring] = [939, 940, 941].map(|x| linear(frame.at(x, 800)[1]));
    // Mixed in linear light; mixing encoded values would give about 0.3.
    let half = (inside + ring) / 2.0;
    assert!((edge - half).abs() < 0.03, "{inside} {edge} {ring}");
}

#[test]
fn nothing_glows_in_the_normal_look() {
    let Some(mut canvas) = Canvas::new("nothing_glows_in_the_normal_look") else {
        return;
    };
    let empty = samples::arena(0, 18.0, 6);
    let full = samples::arena(34, 18.0, 6);
    let brighter_around_balls = |canvas: &mut Canvas, look| {
        let before = canvas.draw(&empty, look);
        let after = canvas.draw(&full, look);
        pixels()
            .filter(|&(x, y)| {
                let near = |ball: &Ball| distance(x, y, ball.center) < 18.0 + 1.0;
                !full.balls.iter().any(near)
                    && (0..3).any(|channel| after.at(x, y)[channel] > before.at(x, y)[channel])
            })
            .count()
    };
    assert_eq!(brighter_around_balls(&mut canvas, Look::Normal), 0);
    // The same measurement does find the halos of the other look.
    assert!(brighter_around_balls(&mut canvas, Look::Neon) > 100_000);

    // Nor does the ring light up the background.
    let frame = canvas.draw(&empty, Look::Normal);
    for (x, y) in pixels().filter(|&(x, y)| distance(x, y, [540.0, 800.0]) > 415.0) {
        let color = frame.at(x, y);
        let dark = color.iter().zip(BACKGROUND).all(|(&a, b)| a <= b + 1);
        assert!(dark, "pixel ({x}, {y}) is {color:?}");
    }
}

#[test]
fn a_full_neon_arena_does_not_drown_in_white() {
    let Some(mut canvas) = Canvas::new("a_full_neon_arena_does_not_drown_in_white") else {
        return;
    };
    let share = |snapshot: &Snapshot, frame: &Frame| {
        let inside: Vec<_> = pixels()
            .filter(|&(x, y)| distance(x, y, snapshot.arena.center) < 395.0)
            .collect();
        let white = inside
            .iter()
            .filter(|&&(x, y)| frame.at(x, y).iter().all(|&channel| channel >= 245))
            .count();
        white as f32 / inside.len() as f32
    };
    for (count, radius) in [(1000, 9.4), (5000, 4.2)] {
        let snapshot = samples::arena(count, radius, 6);
        let frame = canvas.draw(&snapshot, Look::Neon);
        let white = share(&snapshot, &frame);

        // Every ball stands out: its core is much brighter than its own outline.
        let outline = |ball: &Ball| {
            let samples = (0..16).map(|index| {
                let angle = index as f32 * std::f32::consts::TAU / 16.0;
                let [x, y] = ball.center;
                let reach = radius - 0.5;
                let [x, y] = [x + reach * angle.cos(), y + reach * angle.sin()];
                luminance(frame.at(x as u32, y as u32))
            });
            samples.sum::<f32>() / 16.0
        };
        let contrast = snapshot
            .balls
            .iter()
            .map(|ball| {
                let [x, y] = ball.center.map(|value| value as u32);
                luminance(frame.at(x, y)) - outline(ball)
            })
            .fold(f32::INFINITY, f32::min);
        println!("{count} balls: white {white:.4}, lowest contrast {contrast:.1}");
        assert!(white < 0.03, "{count} balls: {white} of the arena is white");
        assert!(contrast > 35.0, "{count} balls: contrast {contrast}");
    }
}

#[test]
fn dark_gradients_are_dithered() {
    let Some(mut canvas) = Canvas::new("dark_gradients_are_dithered") else {
        return;
    };
    for look in Look::ALL {
        let frame = canvas.draw(&samples::arena(34, 18.0, 6), look);
        // A band is a large area of one value. Without dithering most blocks are.
        let blocks = (1300..1700)
            .step_by(16)
            .flat_map(|y| (0..FRAME_WIDTH - 16).step_by(16).map(move |x| (x, y)));
        let (mut flat, mut total) = (0, 0);
        for (left, top) in blocks {
            let first = frame.at(left, top);
            let same = (0..256).all(|index| frame.at(left + index % 16, top + index / 16) == first);
            flat += u32::from(same);
            total += 1;
        }
        println!("{look:?}: {flat} of {total} blocks are flat");
        assert!(flat * 20 < total, "{look:?}: {flat} of {total} blocks");
    }
}

#[test]
fn equal_input_gives_equal_frames() {
    let Some(mut canvas) = Canvas::new("equal_input_gives_equal_frames") else {
        return;
    };
    let mut other = Canvas::new("equal_input_gives_equal_frames").unwrap();
    let (hits, hit_effects) = samples::hits();
    let (burst, burst_effects) = samples::burst(5, 1000, 9.0);
    for look in Look::ALL {
        let first = canvas.draw_with(&hits, &hit_effects, look);
        // Another frame in between leaves no traces.
        let flash = canvas.draw_with(&burst, &burst_effects, look);
        assert!(flash != first);
        assert!(canvas.draw_with(&hits, &hit_effects, look) == first);
        assert!(other.draw_with(&hits, &hit_effects, look) == first);
    }
    assert!(canvas.draw(&hits, Look::Neon) != canvas.draw(&hits, Look::Normal));
}

#[test]
fn the_arena_vanishes_when_the_balls_burst() {
    let Some(mut canvas) = Canvas::new("the_arena_vanishes_when_the_balls_burst") else {
        return;
    };
    // Without balls and particles only the arena and the light of the flash are left.
    let at = |frames| samples::burst(frames, 0, 18.0).0;
    for look in Look::ALL {
        // The shake moves the ring by a few pixels.
        let ring = |frame: &Frame| {
            let line = (370..416).map(|y| luminance(frame.at(540, y)));
            line.fold(0.0, f32::max)
        };
        let full = ring(&canvas.draw(&at(0), look));
        let faded = canvas.draw(&at(15), look);
        let faded = ring(&faded);
        assert!(
            full > 200.0 && faded < full - 60.0,
            "{look:?}: {full}, {faded}"
        );

        // Gone, with its halo and its shadow: the same picture as without any arena. The last
        // frames have neither flash nor shake.
        for frames in [60, 119] {
            let gone = canvas.draw(&at(frames), look);
            let mut nothing = at(frames);
            nothing.arena.radius = 5000.0;
            nothing.blades = Blades::default();
            assert!(gone == canvas.draw(&nothing, look), "{look:?}, {frames}");
            assert!(ring(&gone) < 45.0, "{look:?}: {}", ring(&gone));
        }
    }
}

#[test]
fn scattered_balls_are_drawn_up_to_the_frame_edge() {
    let Some(mut canvas) = Canvas::new("scattered_balls_are_drawn_up_to_the_frame_edge") else {
        return;
    };
    let places = [
        [540.5, 800.5],
        [540.5, 300.5],
        [30.5, 800.5],
        [1060.5, 1880.5],
    ];
    let mut snapshot = samples::burst(60, 0, 18.0).0;
    snapshot.ball_radius = 18.0;
    snapshot.balls = places.iter().map(|&[x, y]| ball(x, y, 0)).collect();
    for look in Look::ALL {
        let frame = canvas.draw(&snapshot, look);
        for (dx, dy) in [(0, 0), (12, 0), (0, -12)] {
            let color = |[x, y]: [f32; 2]| frame.at((x as i32 + dx) as u32, (y as i32 + dy) as u32);
            for place in places {
                // Neon light from the neighborhood may differ slightly.
                for (a, b) in color(place).into_iter().zip(color(places[0])) {
                    assert!(a.abs_diff(b) <= 12, "{look:?}, {place:?}: {a} {b}");
                }
            }
        }
    }
}

#[test]
fn particles_never_hide_balls() {
    let Some(mut canvas) = Canvas::new("particles_never_hide_balls") else {
        return;
    };
    let (snapshot, effects) = samples::hits();
    let without = canvas.draw(&snapshot, Look::Normal);
    let with = canvas.draw_with(&snapshot, &effects, Look::Normal);
    let changed = pixels()
        .filter(|&(x, y)| with.at(x, y) != without.at(x, y))
        .count();
    assert!(changed > 500, "only {changed} pixels show particles");
    for (x, y) in pixels() {
        let covers = |ball: &Ball| distance(x, y, ball.center) < snapshot.ball_radius - 1.0;
        if snapshot.balls.iter().any(covers) {
            assert_eq!(with.at(x, y), without.at(x, y), "pixel ({x}, {y})");
        }
    }
}

#[test]
fn balls_at_the_frame_corners_are_not_shifted() {
    let Some(mut canvas) = Canvas::new("balls_at_the_frame_corners_are_not_shifted") else {
        return;
    };
    let (right, bottom) = (FRAME_WIDTH - 1, FRAME_HEIGHT - 1);
    let corners = [(0, 0), (right, 0), (0, bottom), (right, bottom)];
    let balls = corners
        .iter()
        .map(|&(x, y)| ball(x as f32 + 0.5, y as f32 + 0.5, 0))
        .collect();
    let frame = canvas.draw(&balls_only(6.0, balls), Look::Normal);
    for (x, y) in corners {
        frame.assert_near(x, y, YELLOW, 1);
    }
}

#[test]
fn more_balls_than_the_initial_buffer_holds() {
    let Some(mut canvas) = Canvas::new("more_balls_than_the_initial_buffer_holds") else {
        return;
    };
    let balls = (0..5000)
        .map(|index| {
            ball(
                (index % 100) as f32 * 10.0 + 10.5,
                (index / 100) as f32 * 20.0 + 10.5,
                0,
            )
        })
        .collect();
    let frame = canvas.draw(&balls_only(4.0, balls), Look::Normal);
    frame.assert_near(10, 10, YELLOW, 1);
    frame.assert_near(1000, 990, YELLOW, 1);
}

/// egui polls the shared device too, so another thread may be the one that delivers the
/// "buffer is mapped" callback, possibly after our own wait has already returned. That gap is
/// normally tiny, so each poller also has a slow callback of its own that runs before ours.
#[test]
fn reading_works_while_other_threads_poll_the_device() {
    const POLLERS: usize = 4;
    const READS: usize = 300;
    const SLOW_CALLBACK: Duration = Duration::from_millis(1);

    let Some(gpu) = gpu("reading_works_while_other_threads_poll_the_device") else {
        return;
    };
    let device = gpu.device.clone();
    let mut canvas = Canvas(FrameRenderer::new(gpu.device, gpu.queue).unwrap());
    let expected = canvas.draw(&samples::arena(34, 18.0, 6), Look::Neon);

    let stop = AtomicBool::new(false);
    let failures: Vec<String> = thread::scope(|scope| {
        for _ in 0..POLLERS {
            scope.spawn(|| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("poller"),
                    size: 4,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                while !stop.load(Ordering::Relaxed) {
                    buffer.map_async(wgpu::MapMode::Read, .., |_| thread::sleep(SLOW_CALLBACK));
                    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                    buffer.unmap();
                }
            });
        }
        // Failures are collected, not asserted here, so the pollers always get stopped.
        let failures = (0..READS)
            .filter_map(|_| match canvas.0.read_rgba() {
                Ok(pixels) if pixels == expected.0 => None,
                Ok(_) => Some("wrong pixels".to_owned()),
                Err(error) => Some(error.to_string()),
            })
            .collect();
        stop.store(true, Ordering::Relaxed);
        failures
    });
    assert!(
        failures.is_empty(),
        "{} of {READS} reads failed, first: {}",
        failures.len(),
        failures[0]
    );
}

#[test]
fn reading_from_a_lost_device_is_an_error() {
    let Some(gpu) = gpu("reading_from_a_lost_device_is_an_error") else {
        return;
    };
    let device = gpu.device.clone();
    let mut canvas = Canvas(FrameRenderer::new(gpu.device, gpu.queue).unwrap());
    canvas.draw(&samples::arena(1, 18.0, 6), Look::Neon);

    device.destroy();

    let error = canvas.0.read_rgba().unwrap_err();
    println!("{error}");
}
