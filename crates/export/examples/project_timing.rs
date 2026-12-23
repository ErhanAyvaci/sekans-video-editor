//! Times the export of an editor project: a video in many pieces with its sound, zoomed in, and
//! once more as music.
//!
//! `cargo run --release -p sekans-export --example project_timing -- <video> <folder> [pieces]`

use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;

use sekans_export::media::inspect;
use sekans_export::{CancelToken, FfmpegTools, OutputDate, ProjectJob, export_project};
use sekans_project::{Crop, Point, Project, SoundKind, SoundLayer, Source};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(video), Some(folder)) = (args.next(), args.next()) else {
        return Err("Video ve çıktı klasörü verilmedi".into());
    };
    let pieces = match args.next() {
        Some(number) => number.to_str().ok_or("Sayı okunamıyor")?.parse()?,
        None => 20_u64,
    };
    let cancel = CancelToken::new();
    let tools = FfmpegTools::from_path()?;
    let path = video.to_str().ok_or("Dosya yolu okunamıyor")?;
    let frames = u32::try_from(inspect(&tools, &video, &cancel)?.frames)?;

    let mut project = Project::new("");
    let source = Source::Video {
        path: path.to_owned(),
    };
    let clip = project.add_clip(0, source, frames)?;
    let crop = Crop {
        center: Point { x: 0.4, y: 0.5 },
        zoom: 1.5,
    };
    project.set_clip_crop(clip, crop)?;
    for piece in 1..pieces {
        project.split_clip(u64::from(frames) * piece / pieces)?;
    }
    project.add_sound(SoundLayer::new(SoundKind::Music, path, frames, 0))?;

    let job = ProjectJob {
        project: &project,
        folder: &folder,
        date: OutputDate::today(),
    };
    let started = Instant::now();
    let mut stage = None;
    let export = export_project(&tools, job, &cancel, &mut |progress| {
        if stage != Some(progress.stage) {
            println!("{:.1?}: {}", started.elapsed(), progress.stage);
            stage = Some(progress.stage);
        }
    })?;
    println!(
        "{:.1?}: {} kare, {}",
        started.elapsed(),
        export.video.frames,
        export.video.files.mp4.display()
    );
    Ok(())
}
