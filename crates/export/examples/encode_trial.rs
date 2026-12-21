//! Encodes 120 synthetic frames with every encoder and prints time, size and colour error.
//!
//! `cargo run --release -p sekans-export --example encode_trial -- <output folder>`

#[path = "../tests/support/mod.rs"]
mod support;

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use sekans_export::{
    CancelToken, Encoder, FfmpegTools, Mp4Writer, OutputFiles, select_encoder, try_encoder,
};
use support::{DATE, FRAMES, SPEC, decode, draw, expected_mover_x, measure, write_wav};

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    fs::create_dir_all(&folder)?;
    let tools = FfmpegTools::from_path()?;
    let cancel = CancelToken::new();

    let started = Instant::now();
    let choice = select_encoder(&tools, SPEC, &cancel)?;
    println!("{choice} ({:.2?})", started.elapsed());

    // Drawn up front so that only the encoding is timed. Takes about 1 GB of memory.
    let frames: Vec<Vec<u8>> = (0..FRAMES)
        .map(|index| {
            let mut frame = Vec::new();
            draw(index, &mut frame);
            frame
        })
        .collect();

    for encoder in Encoder::PREFERENCE {
        println!("\n{}", encoder.name());
        if let Err(error) = try_encoder(&tools, encoder, SPEC, &cancel) {
            println!("  çalışmıyor: {error}");
            continue;
        }
        let mode = format!("deneme-{}", encoder.name().replace('_', "-"));
        let output = OutputFiles::reserve(&folder, &mode, DATE)?;
        write_wav(output.wav_path(), 2.0);
        let started = Instant::now();
        let mut writer = Mp4Writer::start(&tools, encoder, SPEC, output, &cancel)?;
        for frame in &frames {
            writer.write_frame(frame)?;
        }
        let video = writer.finish("{}", &[])?;
        println!("  süre: {:.2?}", started.elapsed());
        let output = &video.files.mp4;
        println!("  {}", output.display());
        println!("  boyut: {} bayt", fs::metadata(output)?.len());
        println!("  {:?}", video.info);

        let (mut worst, mut shift, mut in_order) = (0, 0, true);
        let decoded = decode(output, |index, rgba| {
            let measured = measure(rgba);
            worst = worst.max(measured.max_error());
            shift = shift.max(measured.mover_x.abs_diff(expected_mover_x(index)));
            in_order &= measured.index == index;
            if index == FRAMES / 2 {
                for (name, mean, error) in &measured.blocks {
                    println!("  {name}: ortalama {mean:.1?}, en büyük sapma {error}");
                }
            }
        });
        println!(
            "  {decoded} kare, sıra doğru: {in_order}, en büyük renk sapması: {worst}, \
             en büyük kayma: {shift} piksel"
        );
    }
    Ok(())
}
