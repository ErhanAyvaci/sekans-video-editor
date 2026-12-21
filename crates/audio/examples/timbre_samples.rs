//! Writes made-up rounds with every timbre as WAV and M4A for listening.
//!
//! `cargo run --release -p sekans-audio --example timbre_samples -- <output folder>`

#[path = "../tests/support/mod.rs"]
mod support;

use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use sekans_audio::{Score, write_wav};
use sekans_config::Timbre;
use sekans_sim::{EventKind, StepRate, TimedEvent};
use support::{Rehearsal, db, demo_score, flood, play, rms};

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    let technical = folder.join("teknik");
    fs::create_dir_all(&technical)?;

    let (events, duration) = Rehearsal::new(StepRate::Hz240, 1000, 45.0).run();
    describe(&events, duration);
    let goal = Score::from_events(&events, duration);
    let (events, duration) = Rehearsal::new(StepRate::Hz240, 1000, 12.0).run();
    describe(&events, duration);
    let time_up = Score::from_events(&events, duration);

    for timbre in Timbre::ALL {
        let name = match timbre {
            Timbre::Marimba => "1-marimba",
            Timbre::Glass => "2-cam-can",
            Timbre::NeonPluck => "3-neon-pluck",
            Timbre::Kalimba => "4-kalimba",
        };
        write(&folder, name, timbre, &goal, true)?;
        // The score that was approved in T0.6, for comparison with its files.
        write(
            &technical,
            &format!("t06-{name}"),
            timbre,
            &demo_score(),
            false,
        )?;
        write(
            &technical,
            &format!("en-yogun-{name}"),
            timbre,
            &flood(),
            false,
        )?;
    }
    write(
        &folder,
        "5-sure-bitti-neon-pluck",
        Timbre::NeonPluck,
        &time_up,
        true,
    )
}

fn describe(events: &[TimedEvent], duration: f64) {
    let finale = events
        .iter()
        .find(|timed| timed.event.kind == EventKind::Finale);
    println!(
        "{} olay, {duration:.3} s, final {:.3} s, {} top",
        events.len(),
        finale.map_or(0.0, |timed| timed.video_time),
        finale.map_or(0, |timed| timed.event.count),
    );
}

fn write(
    folder: &Path,
    name: &str,
    timbre: Timbre,
    score: &Score,
    for_phone: bool,
) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let sound = play(timbre, score);
    let elapsed = started.elapsed();
    let peak = sound
        .as_flattened()
        .iter()
        .fold(0.0_f32, |a, b| a.max(b.abs()));
    println!(
        "{name}: {} örnek, tepe {:.2} dBFS, ortalama {:.1} dBFS, {elapsed:.0?} ({:.0} kat hızlı)",
        sound.len(),
        db(peak.into()),
        db(rms(&sound)),
        score.duration / elapsed.as_secs_f64(),
    );

    let wav = folder.join(format!("{name}.wav"));
    write_wav(&wav, &sound)?;
    if for_phone {
        let m4a = folder.join(format!("{name}.m4a"));
        let mut arguments: Vec<&OsStr> = Vec::new();
        arguments.extend(["-hide_banner", "-v", "error", "-y", "-i"].map(OsStr::new));
        arguments.push(wav.as_os_str());
        arguments
            .extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(OsStr::new));
        arguments.push(m4a.as_os_str());
        if !Command::new("ffmpeg").args(arguments).status()?.success() {
            return Err(format!("{name}.m4a üretilemedi").into());
        }
    }
    Ok(())
}
