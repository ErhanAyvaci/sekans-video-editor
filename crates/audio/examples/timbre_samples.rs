//! Writes one demo per timbre as WAV and M4A for listening.
//!
//! `cargo run --release -p sekans-audio --example timbre_samples -- <output folder>`

#[path = "../tests/support/mod.rs"]
mod support;

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use sekans_audio::{Timbre, mix, write_wav};

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    fs::create_dir_all(&folder)?;
    let score = support::demo_score();
    println!("{} çarpma, {} s", score.hits.len(), score.duration);

    for timbre in Timbre::ALL {
        let name = match timbre {
            Timbre::Marimba => "1-marimba",
            Timbre::Glass => "2-cam-can",
            Timbre::NeonPluck => "3-neon-pluck",
            Timbre::Kalimba => "4-kalimba",
        };
        let started = Instant::now();
        let sound = mix(timbre, &score);
        println!("{name}: {:.0?}", started.elapsed());

        let wav = folder.join(format!("{name}.wav"));
        write_wav(&wav, &sound)?;
        let status = Command::new("ffmpeg")
            .args(["-hide_banner", "-v", "error", "-y", "-i"])
            .arg(&wav)
            .args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
            .arg(folder.join(format!("{name}.m4a")))
            .status()?;
        if !status.success() {
            return Err(format!("{name}.m4a üretilemedi").into());
        }
    }
    Ok(())
}
