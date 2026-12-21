//! Renders sample frames of every look without a window and saves them as PNG files.
//!
//! `cargo run --release -p sekans-render --example look_frames [-- folder]`

#[path = "../tests/samples/mod.rs"]
mod samples;

use std::{error::Error, fs, fs::File, io::BufWriter, path::Path, path::PathBuf};

use sekans_config::Look;
use sekans_render::{Effects, FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, Gpu};
use sekans_sim::Snapshot;

const DEFAULT_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../logs/T1.4/cikti");

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_FOLDER), PathBuf::from);
    fs::create_dir_all(&folder)?;

    let gpu = Gpu::headless()?;
    println!("Adapter: {}", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue)?;

    let quiet = || Effects::new(1);
    let frames: [(&str, (Snapshot, Effects)); 13] = [
        ("1-top", (samples::arena(1, 18.0, 6), quiet())),
        ("34-top", (samples::arena(34, 18.0, 6), quiet())),
        ("300-top", (samples::arena(300, 17.1, 6), quiet())),
        ("1000-top", (samples::arena(1000, 9.4, 6), quiet())),
        ("5000-top-4px", (samples::arena(5000, 4.0, 6), quiet())),
        ("40-top-40px", (samples::arena(40, 40.0, 6), quiet())),
        ("0-kol", (samples::arena(34, 18.0, 0), quiet())),
        ("12-kol", (samples::arena(34, 18.0, 12), quiet())),
        ("carpma", samples::hits()),
        // Video frames after the burst.
        ("final-parlama", samples::burst(3, 1000, 9.0)),
        ("final-cember-sonerken", samples::burst(9, 1000, 9.0)),
        ("final-sacilma", samples::burst(24, 1000, 9.0)),
        ("final-sacilma-40px", samples::burst(24, 40, 40.0)),
    ];
    for look in Look::ALL {
        for (name, (snapshot, effects)) in &frames {
            renderer.render(snapshot, effects, look);
            let look = format!("{look:?}").to_lowercase();
            let path = folder.join(format!("{look}-{name}.png"));
            save(&path, &renderer.read_rgba()?)?;
            println!("Saved: {}", path.display());
        }
    }
    Ok(())
}

fn save(path: &Path, pixels: &[u8]) -> Result<(), Box<dyn Error>> {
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
