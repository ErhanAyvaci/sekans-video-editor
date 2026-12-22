//! Times the making and reading of preview copies.
//!
//! `cargo run --release -p sekans-export --example proxy_timing -- <folder> [video or sound file]`
//!
//! Without a file a simulation is used.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::Instant;

use sekans_config::{BallMultiplierConfig, GameConfig, ProjectConfig, SpawnRule};
use sekans_export::media::{FrameSource, Proxy, ProxySource, SoundSource, inspect};
use sekans_export::{CancelToken, FfmpegTools};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let folder: PathBuf = args.next().ok_or("Çıktı klasörü verilmedi")?.into();
    let file = args.next();
    let tools = FfmpegTools::from_path()?;
    let cancel = CancelToken::new();

    let Some(file) = file else {
        // Reaches 1000 balls after 28 seconds.
        let config = ProjectConfig {
            mode: GameConfig::BallMultiplier(BallMultiplierConfig {
                spawn_rule: SpawnRule::PlusTwo,
                ..Default::default()
            }),
            ..Default::default()
        };
        return time_proxy(&tools, ProxySource::Simulation(&config), &folder);
    };

    let started = Instant::now();
    let media = inspect(&tools, Path::new(&file), &cancel)?;
    println!("tanıma: {:.2?}", started.elapsed());
    println!("{media:.3?}");
    if media.video.is_some() {
        let mut rgba = Vec::new();
        for from in [0, media.frames / 2, media.frames - 1] {
            let started = Instant::now();
            let end = from + 1;
            let mut source = FrameSource::open(&tools, &media, from..end, (1080, 1920), &cancel)?;
            source.read(&mut rgba)?;
            println!("dosyadan kare {from}: {:.2?}", started.elapsed());
        }
        let started = Instant::now();
        let all = 0..media.frames;
        let mut source = FrameSource::open(&tools, &media, all, (1080, 1920), &cancel)?;
        while source.read(&mut rgba)? {}
        println!(
            "bütün kareler {:?}: {:.2?}",
            source.size(),
            started.elapsed()
        );
    }
    let started = Instant::now();
    let sound = SoundSource::open(&tools, &media, 0, media.frames, 100, &cancel)?.read_all()?;
    println!("ses, {} örnek: {:.2?}", sound.len(), started.elapsed());
    time_proxy(&tools, ProxySource::Media(&media), &folder)
}

fn time_proxy(
    tools: &FfmpegTools,
    source: ProxySource,
    folder: &Path,
) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let mut proxy = Proxy::create(tools, source, folder, &CancelToken::new(), &mut |_, _| {})?;
    let bytes = std::fs::metadata(proxy.path())?.len();
    let frames = proxy.frame_count();
    println!(
        "vekil: {:.2?}, {frames} kare, {:?}, {:.1} MB",
        started.elapsed(),
        proxy.size(),
        bytes as f64 / 1e6
    );
    if proxy.size() == (0, 0) {
        return Ok(());
    }
    let mut rgba = Vec::new();
    let mut times = Vec::new();
    for step in 0..500 {
        // Jumps around like somebody who drags the time line.
        let started = Instant::now();
        proxy.read_frame(step * 7919 % frames, &mut rgba)?;
        times.push(started.elapsed());
    }
    times.sort();
    println!(
        "vekilden kare: ortanca {:.2?}, %99 {:.2?}, en uzun {:.2?}",
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
    Ok(())
}
