//! Times the parts of an export separately, to see what slows it down.
//!
//! `cargo run --release -p sekans-export --example export_timing -- <folder>`

use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;

use sekans_audio::write_wav;
use sekans_config::{BallMultiplierConfig, GameConfig, ProjectConfig, SpawnRule};
use sekans_export::{
    CancelToken, Encoder, ExportJob, FfmpegTools, Mp4Writer, OutputDate, OutputFiles, Stage,
    VideoSpec, draw_frames, export_video,
};
use sekans_sim::Simulation;

fn main() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .ok_or("Çıktı klasörü verilmedi")?
        .into();
    // Reaches 1000 balls after 28 seconds.
    let config = ProjectConfig {
        mode: GameConfig::BallMultiplier(BallMultiplierConfig {
            spawn_rule: SpawnRule::PlusTwo,
            ..Default::default()
        }),
        ..Default::default()
    };
    let cancel = CancelToken::new();
    let tools = FfmpegTools::from_path()?;

    let mut simulation =
        Simulation::from_config(&config).map_err(|errors| format!("{errors:?}"))?;
    let started = Instant::now();
    let mut events = Vec::new();
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
    }
    let video_time = simulation.video_time();
    println!("video: {video_time:.1} s");
    println!("oyun: {:.1?}", started.elapsed());

    // One drawn frame per second is enough to feed FFmpeg with realistic pictures.
    let mut pictures = Vec::new();
    let started = Instant::now();
    let mut index = 0;
    let frames = draw_frames(&config, &cancel, |rgba| {
        if index % 60 == 0 {
            pictures.push(rgba.to_vec());
        }
        index += 1;
        Ok(())
    })?;
    println!("oyun + çizim + okuma: {:.1?}", started.elapsed());

    for encoder in Encoder::PREFERENCE {
        let output = OutputFiles::reserve(&folder, "hiz", OutputDate::today())?;
        write_wav(output.wav_path(), &vec![[0.0; 2]; (frames * 800) as usize])?;
        let started = Instant::now();
        let mut writer = Mp4Writer::start(&tools, encoder, VideoSpec::SHORTS, output, &cancel)?;
        for frame in 0..frames {
            // Changing pictures, but each for a few frames like slow movement.
            writer.write_frame(&pictures[(frame / 60) as usize])?;
        }
        let sent = started.elapsed();
        writer.finish("{}", &[])?;
        let all = started.elapsed();
        println!("yalnızca {}: {sent:.1?}, bitişle {all:.1?}", encoder.name());
    }

    let started = Instant::now();
    let mut stage = None;
    export_video(
        &tools,
        ExportJob {
            config: &config,
            folder: &folder,
            date: OutputDate::today(),
        },
        &cancel,
        &mut |progress| {
            if stage != Some(progress.stage) {
                stage = Some(progress.stage);
                println!("  {:.1?}: {}", started.elapsed(), progress.stage);
            }
            if progress.stage == Stage::Video && progress.frame == 1 {
                println!("  {:.1?}: ilk kare yazıldı", started.elapsed());
            }
        },
    )?;
    let all = started.elapsed().as_secs_f64();
    println!(
        "tam üretim: {all:.1} s, gerçek zamanın {:.1} katı hızlı",
        video_time / all
    );
    Ok(())
}
