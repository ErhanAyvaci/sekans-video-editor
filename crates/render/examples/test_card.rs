//! Renders the test card without a window and saves it as a PNG.
//!
//! `cargo run -p sekans-render --example test_card [-- output.png]`

use std::{error::Error, fs, fs::File, io::BufWriter, path::PathBuf};

use sekans_render::{FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, Gpu, test_card};

const DEFAULT_OUTPUT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../logs/T0.3/cikti/test-karesi.png"
);

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_OUTPUT), PathBuf::from);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }

    let gpu = Gpu::headless()?;
    println!("Adapter: {}", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue)?;
    renderer.render(&test_card::scene());
    let pixels = renderer.read_rgba()?;

    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(&path)?),
        FRAME_WIDTH,
        FRAME_HEIGHT,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    println!("Saved: {}", path.display());
    Ok(())
}
