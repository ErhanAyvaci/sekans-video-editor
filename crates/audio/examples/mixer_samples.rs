//! Mixes a small timeline into WAV files and measures how fast the mixer is.
//!
//! `cargo run --release -p sekans-audio --example mixer_samples -- <output folder>`

#[path = "../tests/support/mod.rs"]
mod support;

use std::error::Error;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use sekans_audio::{Frame, Memory, Mixer, SAMPLE_RATE, Track, mix_down};
use sekans_config::Timbre;
use support::{click_level, db, demo_score, part, play};

const RATE: u64 = SAMPLE_RATE as u64;

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    std::fs::create_dir_all(&folder)?;

    let game: Arc<[Frame]> = play(Timbre::Kalimba, &demo_score()).into();
    let other: Arc<[Frame]> = play(Timbre::Glass, &demo_score()).into();
    let track = |start: u64, length: u64, sound: &Arc<[Frame]>, offset: u64| Track {
        start,
        length,
        volume: 1.0,
        fade_in: 0,
        fade_out: 0,
        continues: None,
        samples: Memory {
            sound: sound.clone(),
            offset,
        },
    };

    // Split at 9 s, in the middle of dense notes; the other game fades in and out below.
    for (name, continues) in [("1-birlesik-klip", Some(0)), ("2-isaretsiz-klip", None)] {
        let second = Track {
            continues,
            ..track(9 * RATE, 7 * RATE / 2, &game, 9 * RATE)
        };
        let below = Track {
            volume: 0.4,
            fade_in: 2 * RATE,
            fade_out: 2 * RATE,
            ..track(2 * RATE, 9 * RATE, &other, 0)
        };
        let tracks = vec![track(0, 9 * RATE, &game, 0), second, below];
        let length = 25 * RATE / 2;
        let mut mixer = Mixer::new(tracks, length);
        let mut sound = vec![[0.0; 2]; length as usize];
        mixer.fill(&mut sound);
        println!(
            "{name}: ek yerinde tık {:.1} dBFS, öncesinde {:.1} dBFS",
            db(click_level(part(&sound, 8.99, 9.01))),
            db(click_level(part(&sound, 8.0, 8.9))),
        );
        let path = folder.join(format!("{name}.wav"));
        let _ = mix_down(&mut mixer, &path, |_| ControlFlow::Continue(()))?;
    }

    // Ten minutes with 20 parts at once, half of the time within fades.
    let length = 600 * RATE;
    let long: Arc<[Frame]> = game.iter().copied().cycle().take(length as usize).collect();
    let tracks: Vec<_> = (0..20)
        .map(|n| Track {
            volume: 0.2,
            fade_in: length / 4,
            fade_out: length / 4,
            ..track(0, length, &long, n * 1000)
        })
        .collect();
    let mut mixer = Mixer::new(tracks, length);
    let mut out = [[0.0; 2]; 480];
    let (start, mut slowest) = (Instant::now(), 0.0_f64);
    while mixer.position() < length {
        let block = Instant::now();
        mixer.fill(&mut out);
        slowest = slowest.max(block.elapsed().as_secs_f64());
    }
    let speed = 600.0 / start.elapsed().as_secs_f64();
    println!(
        "20 parça: gerçek zamanın {speed:.0} katı, en yavaş 10 ms'lik tampon {:.3} ms",
        slowest * 1e3
    );
    let path = folder.join("3-yirmi-parca.wav");
    let start = Instant::now();
    let _ = mix_down(&mut mixer, &path, |_| ControlFlow::Continue(()))?;
    let speed = 600.0 / start.elapsed().as_secs_f64();
    println!("WAV'a yazarken: gerçek zamanın {speed:.0} katı");
    Ok(())
}
