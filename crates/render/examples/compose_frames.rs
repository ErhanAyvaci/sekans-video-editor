//! Renders sample frames of the editor and saves them as PNG files.
//!
//! `cargo run --release -p sekans-render --example compose_frames [-- folder]`

#[path = "../tests/samples/mod.rs"]
mod samples;

use std::{
    error::Error,
    fs::{self, File},
    io::BufWriter,
    path::{Path, PathBuf},
};

use sekans_config::Look;
use sekans_render::{
    Animation, AnimationKind, Compositor, FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, Gpu, Image,
    Picture, Text, TextStyle,
};

const DEFAULT_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../logs/T2.3/cikti");

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_FOLDER), PathBuf::from);
    fs::create_dir_all(&folder)?;

    let gpu = Gpu::headless()?;
    println!("Adapter: {}", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device.clone(), gpu.queue.clone())?;
    let mut compositor = Compositor::new(gpu.device, gpu.queue)?;
    let save = |name: &str, compositor: &Compositor| -> Result<(), Box<dyn Error>> {
        let path = folder.join(format!("{name}.png"));
        save_png(&path, &compositor.read_rgba()?, [FRAME_WIDTH, FRAME_HEIGHT])
    };

    let all = [
        ("1000 topa ulaşabilir mi?", TextStyle::Neon, false, 200.0),
        ("Neon ve kutulu\nğüşıöç", TextStyle::Neon, true, 480.0),
        (
            "ĞÜŞİÖÇ ğüşıöç\nİĞNE, ığdır, fişi",
            TextStyle::Outlined,
            false,
            800.0,
        ),
        ("Kenarlıklı ve kutulu", TextStyle::Outlined, true, 1080.0),
        ("Sade yazı: sessizce izle", TextStyle::Plain, false, 1320.0),
        (
            "Bu altyazı uzun olduğu için kendiliğinden satırlara bölünür ve ortalanır.",
            TextStyle::Plain,
            true,
            1580.0,
        ),
    ]
    .map(|(content, style, boxed, y)| text(content, style, boxed, [540.0, y]));
    let flat = |color: [u8; 3]| {
        let [r, g, b] = color;
        [r, g, b, 255].repeat((FRAME_WIDTH * FRAME_HEIGHT) as usize)
    };
    for (name, color) in [
        ("bicimler-koyu", [18, 20, 28]),
        ("bicimler-acik", [240, 240, 236]),
        ("bicimler-orta", [128, 140, 120]),
    ] {
        let pixels = flat(color);
        compositor.render(Some(rgba(&pixels, [FRAME_WIDTH, FRAME_HEIGHT])), &all)?;
        save(name, &compositor)?;
    }

    // On top of a game that never leaves the graphics device.
    let (snapshot, effects) = samples::burst(3, 1000, 9.0);
    renderer.render(&snapshot, &effects, Look::Neon);
    let game = Picture {
        image: Image::Frame(&renderer),
        center: [0.5; 2],
        zoom: 1.0,
    };
    compositor.render(Some(game), &all)?;
    save("bicimler-oyun", &compositor)?;
    let coming = all.map(|text| Text {
        enter: Animation {
            kind: AnimationKind::Pop,
            frames: 20,
        },
        frame: 4,
        ..text
    });
    compositor.render(Some(game), &coming)?;
    save("bicimler-giris", &compositor)?;
    let zoomed = Picture {
        zoom: 2.5,
        center: [0.5, 0.42],
        ..game
    };
    compositor.render(Some(zoomed), &[])?;
    save("oyun-yakin", &compositor)?;

    let size = [3840, 2160];
    let landscape = landscape(size);
    save_png(
        &folder.join("yatay-kaynak.png"),
        &shrunk(&landscape, size, 4),
        [size[0] / 4, size[1] / 4],
    )?;
    for (name, center, zoom) in [
        ("yatay-orta", 0.5, 1.0),
        ("yatay-sol", 0.0, 1.0),
        ("yatay-yakin", 0.5, 4.0),
    ] {
        let picture = Picture {
            center: [center, 0.5],
            zoom,
            ..rgba(&landscape, size)
        };
        compositor.render(Some(picture), &all[5..])?;
        save(name, &compositor)?;
    }
    let tall = [2160, 3840];
    compositor.render(Some(rgba(&zone_plate(tall), tall)), &[])?;
    save("kucultme-4k-dikey", &compositor)?;

    // One row per kind, from the first frame of the entry to the last one of the exit.
    let background = flat([70, 90, 120]);
    let shown = [0, 2, 5, 9, 14, 30, 52, 55, 57, 59];
    let (width, height) = (540_usize, 300_usize);
    for (name, style, boxed) in [
        ("outlined", TextStyle::Outlined, false),
        ("boxed", TextStyle::Plain, true),
        ("neon", TextStyle::Neon, false),
        ("neon-boxed", TextStyle::Neon, true),
    ] {
        let mut strip = Vec::new();
        for kind in [
            AnimationKind::Fade,
            AnimationKind::Slide,
            AnimationKind::Pop,
        ] {
            let mut cells = Vec::new();
            for frame in shown {
                let moving = Text {
                    enter: Animation { kind, frames: 18 },
                    exit: Animation { kind, frames: 10 },
                    frame,
                    ..text("Hazır mı?", style, boxed, [540.0, 960.0])
                };
                let picture = rgba(&background, [FRAME_WIDTH, FRAME_HEIGHT]);
                compositor.render(Some(picture), &[moving])?;
                cells.push(compositor.read_rgba()?);
            }
            for y in 960 - height / 2..960 + height / 2 {
                for cell in &cells {
                    let start = (y * FRAME_WIDTH as usize + 270) * 4;
                    strip.extend_from_slice(&cell[start..start + width * 4]);
                }
            }
        }
        let size = [width * shown.len(), height * 3];
        let small = shrunk(&strip, size.map(|side| side as u32), 2);
        let path = folder.join(format!("animasyon-{name}.png"));
        save_png(&path, &small, size.map(|side| side as u32 / 2))?;
    }

    let long = "Çok uzun bir yazı da kenar boşluğunun içinde kalır. ".repeat(40);
    let one = text(&long, TextStyle::Outlined, false, [540.0, 960.0]);
    compositor.render(None, &[one])?;
    save("cok-uzun", &compositor)?;
    println!("Saved in {}", folder.display());
    Ok(())
}

fn text(content: &str, style: TextStyle, boxed: bool, center: [f32; 2]) -> Text<'_> {
    Text {
        text: content,
        center,
        size: match style {
            TextStyle::Plain => 56.0,
            _ => 84.0,
        },
        style,
        boxed,
        enter: Animation::default(),
        exit: Animation::default(),
        frame: 0,
        length: 60,
    }
}

fn rgba(pixels: &[u8], [width, height]: [u32; 2]) -> Picture<'_> {
    Picture {
        image: Image::Rgba {
            pixels,
            width,
            height,
        },
        center: [0.5; 2],
        zoom: 1.0,
    }
}

/// Rings that get finer towards the edges: every mistake in resizing shows as false rings.
fn zone_plate([width, height]: [u32; 2]) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (
                x as f32 - width as f32 / 2.0,
                y as f32 - height as f32 / 2.0,
            );
            let phase = (dx * dx + dy * dy) * std::f32::consts::PI / height as f32;
            // Even in linear light, or the picture itself would hold false rings.
            let light = 0.5 + 0.5 * phase.cos();
            let value = (255.0 * (1.055 * light.powf(1.0 / 2.4) - 0.055).max(0.0)) as u8;
            pixels.extend([value, value, value, 255]);
        }
    }
    pixels
}

/// Sky, checkered ground, circles and thin slanted lines.
fn landscape([width, height]: [u32; 2]) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / height as f32, y as f32 / height as f32);
            let mut color = if v < 0.6 {
                [90.0 + 120.0 * v, 150.0 + 90.0 * v, 235.0]
            } else {
                let depth = 1.0 / (v - 0.55);
                let tile = ((u - 0.89) * depth * 4.0).floor() + (depth * 4.0).floor();
                [[60.0, 130.0, 70.0], [200.0, 215.0, 150.0]][tile.rem_euclid(2.0) as usize]
            };
            for (index, hue) in [
                [230.0, 70.0, 60.0],
                [250.0, 190.0, 40.0],
                [150.0, 70.0, 210.0],
            ]
            .into_iter()
            .enumerate()
            {
                let center = [0.3 + 0.59 * index as f32, 0.45];
                if (u - center[0]).hypot(v - center[1]) < 0.14 {
                    color = hue;
                }
            }
            if (u * 40.0 + v * 7.0).fract() < 0.05 && v < 0.25 {
                color = [20.0; 3];
            }
            pixels.extend(color.map(|channel| channel as u8));
            pixels.push(255);
        }
    }
    pixels
}

/// Averages blocks of pixels; good enough for overviews.
fn shrunk(pixels: &[u8], [width, height]: [u32; 2], step: u32) -> Vec<u8> {
    let mut small = Vec::new();
    for y in 0..height / step {
        for x in 0..width / step {
            for channel in 0..4 {
                let sum: u32 = (0..step * step)
                    .map(|index| {
                        let (x, y) = (x * step + index % step, y * step + index / step);
                        u32::from(pixels[((y * width + x) * 4 + channel) as usize])
                    })
                    .sum();
                small.push((sum / (step * step)) as u8);
            }
        }
    }
    small
}

fn save_png(path: &Path, pixels: &[u8], [width, height]: [u32; 2]) -> Result<(), Box<dyn Error>> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}
