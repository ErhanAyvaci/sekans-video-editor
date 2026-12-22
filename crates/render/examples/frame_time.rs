//! Measures how long one frame with texts takes on the processor and on the graphics device, and
//! how fast frames can be read back.
//!
//! `cargo run --release -p sekans-render --example frame_time`

#[path = "../tests/samples/mod.rs"]
mod samples;

use std::{
    error::Error,
    hint::black_box,
    time::{Duration, Instant},
};

use sekans_config::{ArmConfig, Look, TextConfig, styles};
use sekans_render::{Effects, FrameReader, FrameRenderer, wgpu};
use sekans_sim::{EventKind, Snapshot, TimedEvent};

const FRAMES: usize = 300;

fn main() -> Result<(), Box<dyn Error>> {
    let (device, queue) = pollster::block_on(open())?;
    let info = device.adapter_info();
    println!("{} ({}), {FRAMES} frames each", info.name, info.backend);
    let mut renderer = FrameRenderer::new(device.clone(), queue.clone())?;
    let clock = GpuClock::new(&device, &queue);

    // Letters are drawn once, in the first frame that needs them.
    renderer.render(&samples::arena(10, 9.0, 6), &Effects::new(1), Look::Neon);
    renderer.set_texts(&TextConfig::default());
    for (name, snapshot) in [
        ("title, subtitle and counter", samples::arena(10, 9.0, 6)),
        (
            "result (without the frames before)",
            samples::burst(60, 10, 9.0).0,
        ),
    ] {
        let start = Instant::now();
        renderer.render(&snapshot, &Effects::new(1), Look::Neon);
        println!(
            "First frame with {name}: CPU {:.1} ms",
            milliseconds(start.elapsed())
        );
    }

    // The graphics device needs some work before it runs at full speed.
    for _ in 0..3 * FRAMES {
        renderer.render(&samples::arena(100, 9.4, 6), &Effects::new(1), Look::Neon);
        device.poll(wgpu::PollType::wait_indefinitely())?;
    }

    let press = |direction| press(1000, 9.4, direction);
    for (name, mut snapshot) in [
        ("1000 balls", samples::arena(1000, 9.4, 6)),
        ("1000 squeezed balls, press from top", press("from_top")),
        ("1000 squeezed balls, press from sides", press("from_sides")),
        ("5000 balls", samples::arena(5000, 4.2, 6)),
    ] {
        // A frame with 400 collisions, so that the particles are at their limit.
        let events: Vec<TimedEvent> = (0..400)
            .map(|index| {
                let angle = index as f32;
                let position = [540.0 + 390.0 * angle.cos(), 800.0 + 390.0 * angle.sin()];
                samples::event(samples::TICK, EventKind::WallHit, position, 1.0)
            })
            .collect();
        for look in Look::ALL {
            let (mut advance, mut render, mut gpu) = (Vec::new(), Vec::new(), Vec::new());
            for frame in 0..FRAMES {
                // Another number on the counter in every frame.
                snapshot.count = frame as u32;
                let mut effects = Effects::new(1);
                let start = Instant::now();
                effects.advance(&snapshot, &events);
                advance.push(start.elapsed());

                clock.start();
                let start = Instant::now();
                renderer.render(&snapshot, &effects, look);
                render.push(start.elapsed());
                gpu.push(clock.stop()?);
            }
            // Without waiting in between: what the export could reach at most.
            let effects = Effects::new(1);
            let start = Instant::now();
            for _ in 0..FRAMES {
                renderer.render(&snapshot, &effects, look);
            }
            device.poll(wgpu::PollType::wait_indefinitely())?;
            let throughput = start.elapsed() / FRAMES as u32;
            println!(
                "{name}, {look:?}: particles {}, CPU {}, GPU {}, back to back {:.3} ms",
                summary(advance),
                summary(render),
                summary(gpu),
                milliseconds(throughput)
            );
            // With reading: one frame after the other, then several on their way at once.
            let start = Instant::now();
            for _ in 0..FRAMES {
                renderer.render(&snapshot, &effects, look);
                black_box(renderer.read_rgba()?);
            }
            let one_by_one = start.elapsed() / FRAMES as u32;
            let mut reader = FrameReader::new(&renderer);
            let start = Instant::now();
            for _ in 0..FRAMES {
                renderer.render(&snapshot, &effects, look);
                black_box(reader.push(&renderer)?);
            }
            while let Some(pixels) = reader.pop()? {
                black_box(pixels);
            }
            let ring = start.elapsed() / FRAMES as u32;
            println!(
                "    render and read: read_rgba {:.3} ms, FrameReader {:.3} ms ({:.0} frames/s)",
                milliseconds(one_by_one),
                milliseconds(ring),
                1.0 / ring.as_secs_f64()
            );
        }
    }
    Ok(())
}

/// The same balls with a closed press, all of them pressed flat and glowing.
fn press(count: usize, radius: f32, direction: &'static str) -> Snapshot {
    let mut snapshot = samples::arena(count, radius, 6);
    let press = styles::find("press").expect("the press exists");
    let mut arms = ArmConfig::new(press, radius);
    arms.change("direction", direction, radius);
    let motion = arms.motion(radius);
    let closed = 0.49 * f64::from(arms.number("duration"));
    motion.place(closed, &mut snapshot.arms);
    snapshot.parts.clear();
    motion.parts(closed, &snapshot.arms, &mut snapshot.parts);
    snapshot.hub_radius = 0.0;
    for ball in &mut snapshot.balls {
        (ball.squash, ball.glow) = (0.5, 1.0);
    }
    snapshot
}

fn summary(mut times: Vec<Duration>) -> String {
    times.sort();
    let at = |share: usize| milliseconds(times[(times.len() - 1) * share / 100]);
    format!("{:.3} ms (99%: {:.3})", at(50), at(99))
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// Like `Gpu::headless`, with time measurement switched on.
async fn open() -> Result<(wgpu::Device, wgpu::Queue), Box<dyn Error>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY),
        ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await?;
    Ok(adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TIMESTAMP_QUERY
                | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            ..Default::default()
        })
        .await?)
}

/// Writes one time stamp before and one after the work submitted in between.
struct GpuClock<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    stamps: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readable: wgpu::Buffer,
}

impl<'a> GpuClock<'a> {
    fn new(device: &'a wgpu::Device, queue: &'a wgpu::Queue) -> Self {
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("time stamps"),
                size: 16,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            device,
            queue,
            stamps: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("time stamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            readable: buffer(wgpu::BufferUsages::MAP_READ),
        }
    }

    fn start(&self) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.write_timestamp(&self.stamps, 0);
        self.queue.submit([encoder.finish()]);
    }

    fn stop(&self) -> Result<Duration, Box<dyn Error>> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.write_timestamp(&self.stamps, 1);
        encoder.resolve_query_set(&self.stamps, 0..2, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.readable, 0, 16);
        self.queue.submit([encoder.finish()]);
        self.readable
            .map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        let bytes = self.readable.get_mapped_range(..)?.to_vec();
        self.readable.unmap();
        let stamp = |half: usize| u64::from_le_bytes(bytes[half * 8..][..8].try_into().unwrap());
        let ticks = (stamp(1) - stamp(0)) as f64;
        let nanoseconds = ticks * f64::from(self.queue.get_timestamp_period());
        Ok(Duration::from_secs_f64(nanoseconds / 1e9))
    }
}
