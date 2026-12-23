//! Measures how long one frame of the editor takes.
//!
//! `cargo run --release -p sekans-render --example compose_time`

use std::{
    error::Error,
    hint::black_box,
    time::{Duration, Instant},
};

use sekans_config::Look;
use sekans_render::{
    Animation, AnimationKind, Compositor, Effects, FrameReader, FrameRenderer, Gpu, Image, Picture,
    Text, TextStyle, wgpu,
};
use sekans_sim::Snapshot;

const FRAMES: u32 = 300;

fn main() -> Result<(), Box<dyn Error>> {
    let gpu = Gpu::headless()?;
    println!("{}, {FRAMES} frames each", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device.clone(), gpu.queue.clone())?;
    renderer.render(&Snapshot::default(), &Effects::new(1), Look::Neon);
    let mut compositor = Compositor::new(gpu.device.clone(), gpu.queue)?;

    let still = Animation::default();
    let slow = Animation {
        kind: AnimationKind::Pop,
        frames: FRAMES,
    };
    let texts = |frame, enter, count| {
        let contents = [
            ("1000 topa ulaşabilir mi?", TextStyle::Neon, false),
            ("Beyaz ve koyu kenarlıklı", TextStyle::Outlined, false),
            (
                "Kutunun içinde uzun bir altyazı, iki satır",
                TextStyle::Plain,
                true,
            ),
            ("Sade bir yazı", TextStyle::Plain, false),
            ("Beşinci yazı", TextStyle::Neon, true),
        ];
        let mut texts = Vec::new();
        for (index, (text, style, boxed)) in contents.into_iter().take(count).enumerate() {
            texts.push(Text {
                text,
                style,
                boxed,
                center: [540.0, 300.0 + 300.0 * index as f32],
                size: 72.0,
                enter,
                exit: still,
                frame,
                length: FRAMES,
            });
        }
        texts
    };

    let pixels = |width: u32, height: u32| -> Vec<u8> {
        (0..width * height * 4)
            .map(|i| (i / 7 % 251) as u8)
            .collect()
    };
    let (small, wide, tall) = (pixels(1080, 1920), pixels(3840, 2160), pixels(2160, 3840));
    let picture = |pixels, width, height| Picture {
        image: Image::Rgba {
            pixels,
            width,
            height,
        },
        center: [0.5; 2],
        zoom: 1.0,
    };
    let small = picture(&small, 1080, 1920);
    let game = Picture {
        image: Image::Frame(&renderer),
        ..small
    };

    let start = Instant::now();
    compositor.render(Some(small), &texts(0, still, 5))?;
    println!(
        "first frame with 5 texts: {:.1} ms",
        milliseconds(start.elapsed())
    );

    for (name, picture, enter, count) in [
        ("1080x1920, no text", small, still, 0),
        ("1080x1920, 5 texts", small, still, 5),
        ("1080x1920, 5 moving texts", small, slow, 5),
        (
            "1080x1920 zoom 1.5, 5 texts",
            Picture { zoom: 1.5, ..small },
            still,
            5,
        ),
        ("game on the GPU, 5 texts", game, still, 5),
        ("3840x2160, 5 texts", picture(&wide, 3840, 2160), still, 5),
        ("2160x3840, 5 texts", picture(&tall, 2160, 3840), still, 5),
    ] {
        // One frame at a time, until the graphics device is done with it.
        let mut times = Vec::new();
        for frame in 0..FRAMES {
            let texts = texts(frame, enter, count);
            let start = Instant::now();
            compositor.render(Some(picture), &texts)?;
            gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
            times.push(start.elapsed());
        }
        times.sort();
        // As the export does it.
        let mut reader = FrameReader::new(&compositor);
        let start = Instant::now();
        for frame in 0..FRAMES {
            compositor.render(Some(picture), &texts(frame, enter, count))?;
            black_box(reader.push(&compositor)?);
        }
        while let Some(pixels) = reader.pop()? {
            black_box(pixels);
        }
        println!(
            "{name}: {:.2} ms (99%: {:.2}), with FrameReader {:.2} ms",
            milliseconds(times[times.len() / 2]),
            milliseconds(times[times.len() * 99 / 100]),
            milliseconds(start.elapsed() / FRAMES)
        );
    }
    Ok(())
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
