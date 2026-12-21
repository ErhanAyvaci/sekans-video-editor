//! Draws on the real graphics device and checks the pixels that come back.

use std::{
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use sekans_render::{
    Circle, FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, Gpu, RenderError, Scene, Srgb,
    test_card, wgpu,
};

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

fn renderer(test: &str) -> Option<FrameRenderer> {
    let gpu = gpu(test)?;
    Some(FrameRenderer::new(gpu.device, gpu.queue).unwrap())
}

fn draw(renderer: &mut FrameRenderer, scene: &Scene) -> Vec<u8> {
    renderer.render(scene);
    let pixels = renderer.read_rgba().unwrap();
    assert_eq!(pixels.len(), FRAME_BYTES);
    pixels
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * FRAME_WIDTH + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

#[track_caller]
fn assert_pixel(pixels: &[u8], x: u32, y: u32, Srgb([r, g, b]): Srgb) {
    assert_eq!(pixel(pixels, x, y), [r, g, b, 255], "pixel ({x}, {y})");
}

#[test]
fn test_card_has_exact_colors_and_positions() {
    let Some(mut renderer) = renderer("test_card_has_exact_colors_and_positions") else {
        return;
    };
    let scene = test_card::scene();
    let pixels = draw(&mut renderer, &scene);

    // Ring: white on all four sides, black just inside and outside.
    for (x, y) in [(540, 400), (540, 1200), (140, 800), (940, 800)] {
        assert_pixel(&pixels, x, y, Srgb::WHITE);
    }
    for (x, y) in [(540, 390), (540, 410), (130, 800), (150, 800), (930, 800)] {
        assert_pixel(&pixels, x, y, Srgb::BLACK);
    }
    for (x, y) in [(0, 0), (1079, 0), (0, 1919), (1079, 1919)] {
        assert_pixel(&pixels, x, y, Srgb::BLACK);
    }

    // The solid pixels of each filled circle have the right centroid and area.
    for circle in scene
        .circles
        .iter()
        .filter(|circle| circle.stroke.is_none())
    {
        let Srgb([r, g, b]) = circle.color;
        let (mut count, mut sum_x, mut sum_y) = (0.0, 0.0, 0.0);
        for y in 0..FRAME_HEIGHT {
            for x in 0..FRAME_WIDTH {
                if pixel(&pixels, x, y) == [r, g, b, 255] {
                    count += 1.0;
                    sum_x += f64::from(x) + 0.5;
                    sum_y += f64::from(y) + 0.5;
                }
            }
        }
        let [x, y] = circle.center.map(f64::from);
        assert!(
            (sum_x / count - x).abs() < 0.05 && (sum_y / count - y).abs() < 0.05,
            "{circle:?} is centered at ({}, {})",
            sum_x / count,
            sum_y / count
        );
        // Edge pixels are blended, so the solid area is about half a pixel smaller in radius.
        let solid_radius = (count / std::f64::consts::PI).sqrt();
        let expected = f64::from(circle.radius) - 0.5;
        assert!(
            (solid_radius - expected).abs() < 0.3,
            "{circle:?} has a solid radius of {solid_radius}"
        );
    }
}

#[test]
fn edges_are_smooth() {
    let Some(mut renderer) = renderer("edges_are_smooth") else {
        return;
    };
    // The edge at x = 600.5 cuts pixel 600 in half.
    let pixels = draw(
        &mut renderer,
        &Scene {
            background: Srgb::BLACK,
            circles: vec![Circle {
                center: [500.0, 960.5],
                radius: 100.5,
                color: Srgb::WHITE,
                stroke: None,
            }],
        },
    );
    assert_pixel(&pixels, 599, 960, Srgb::WHITE);
    assert_pixel(&pixels, 601, 960, Srgb::BLACK);
    // Half coverage in linear light is 188 in sRGB; blending encoded values would give 128.
    let [edge, ..] = pixel(&pixels, 600, 960);
    assert!((186..=190).contains(&edge), "edge pixel is {edge}");
}

#[test]
fn frame_corners_are_not_shifted_and_old_frames_are_cleared() {
    let Some(mut renderer) = renderer("frame_corners_are_not_shifted_and_old_frames_are_cleared")
    else {
        return;
    };
    draw(&mut renderer, &test_card::scene());

    let background = Srgb([20, 30, 40]);
    let corners = [
        (0, 0, Srgb([255, 0, 0])),
        (FRAME_WIDTH - 1, 0, Srgb([0, 255, 0])),
        (0, FRAME_HEIGHT - 1, Srgb([0, 0, 255])),
        (FRAME_WIDTH - 1, FRAME_HEIGHT - 1, Srgb([255, 255, 0])),
    ];
    let pixels = draw(
        &mut renderer,
        &Scene {
            background,
            circles: corners
                .iter()
                .map(|&(x, y, color)| Circle {
                    center: [x as f32 + 0.5, y as f32 + 0.5],
                    radius: 5.0,
                    color,
                    stroke: None,
                })
                .collect(),
        },
    );
    for (x, y, color) in corners {
        assert_pixel(&pixels, x, y, color);
    }
    assert_pixel(&pixels, 540, 800, background);
    assert_pixel(&pixels, 540, 1919, background);
}

#[test]
fn more_circles_than_the_initial_buffer_holds() {
    let Some(mut renderer) = renderer("more_circles_than_the_initial_buffer_holds") else {
        return;
    };
    let color = Srgb([200, 100, 50]);
    let circles = (0..3000)
        .map(|index| Circle {
            center: [
                (index % 50) as f32 * 20.0 + 10.5,
                (index / 50) as f32 * 20.0 + 10.5,
            ],
            radius: 5.0,
            color,
            stroke: None,
        })
        .collect();
    let pixels = draw(
        &mut renderer,
        &Scene {
            background: Srgb::BLACK,
            circles,
        },
    );
    assert_pixel(&pixels, 10, 10, color);
    assert_pixel(&pixels, 990, 1190, color);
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
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue).unwrap();
    let expected = draw(&mut renderer, &test_card::scene());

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
            .filter_map(|_| match renderer.read_rgba() {
                Ok(pixels) if pixels == expected => None,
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
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue).unwrap();
    draw(&mut renderer, &test_card::scene());

    device.destroy();

    let error = renderer.read_rgba().unwrap_err();
    println!("{error}");
}
