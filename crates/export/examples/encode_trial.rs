//! Encodes 120 synthetic frames with every encoder and prints time, size and colour error.
//!
//! `cargo run --release -p sekans-export --example encode_trial -- <output folder>`

#[path = "../tests/support/mod.rs"]
mod support;

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use sekans_export::{Encoder, FfmpegTools, Mp4Writer, select_encoder, try_encoder};
use support::{FRAMES, SPEC, decode, draw, expected_mover_x, measure, write_wav};

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    fs::create_dir_all(&folder)?;
    let tools = FfmpegTools::from_path()?;

    let started = Instant::now();
    let choice = select_encoder(&tools, SPEC)?;
    println!("{choice} ({:.2?})", started.elapsed());

    let wav = folder.join("deneme sesi.wav");
    write_wav(&wav, 2.0);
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
        if let Err(error) = try_encoder(&tools, encoder, SPEC) {
            println!("  çalışmıyor: {error}");
            continue;
        }
        let output = folder.join(format!("deneme_{}.mp4", encoder.name()));
        let started = Instant::now();
        let mut writer = Mp4Writer::start(&tools, encoder, SPEC, &wav, &output)?;
        for frame in &frames {
            writer.write_frame(frame)?;
        }
        let video = writer.finish()?;
        println!("  süre: {:.2?}", started.elapsed());
        println!("  boyut: {} bayt", fs::metadata(&output)?.len());
        println!("  {:?}", video.info);

        let (mut worst, mut shift, mut in_order) = (0, 0, true);
        let decoded = decode(&output, |index, rgba| {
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
