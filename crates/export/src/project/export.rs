use std::collections::BTreeMap;
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use sekans_config::{APP_VERSION, ProjectConfig};
use sekans_project::{Clip, Project, Source};
use sekans_sim::FRAMES_PER_SECOND;

use super::mix::mix_project;
use super::pictures::draw_project;
use super::plan::{PlannedSound, SoundOrigin, sounds};
use super::story::{keyframes, script};
use crate::draw::{Rehearsal, rehearse};
use crate::export::{caught, encode, with_encoder};
use crate::media::{MediaFile, inspect};
use crate::{
    CancelToken, Export, ExportError, FfmpegTools, OutputDate, OutputFiles, Progress, Stage,
};

/// What to export and where to.
#[derive(Debug, Clone, Copy)]
pub struct ProjectJob<'a> {
    /// `app_version` is replaced with the running version.
    pub project: &'a Project,
    /// Created if needed. See [`default_folder`](crate::default_folder).
    pub folder: &'a Path,
    /// Part of the file name.
    pub date: OutputDate,
}

/// The files of a project by their paths, as they are written there.
pub(super) type Files<'a> = BTreeMap<&'a str, MediaFile>;

/// The different games of a project.
pub(super) type Games<'a> = Vec<(&'a Arc<ProjectConfig>, Rehearsal)>;

/// Produces the MP4, JSON and script file of a project.
///
/// Works like [`export_video`](crate::export_video), also after errors and when it is cancelled.
/// All files are looked at before anything is written. This is not a stage: `progress` is called
/// for the first time after it. [`Stage::Simulation`] is left out if there are no simulations, and
/// its frames are those of all different games together.
pub fn export_project(
    tools: &FfmpegTools,
    job: ProjectJob,
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Export, ExportError> {
    caught(|| run(tools, job, cancel, progress))
}

fn run(
    tools: &FfmpegTools,
    job: ProjectJob,
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Export, ExportError> {
    /// A WAV file cannot hold much more.
    const LONGEST_HOURS: u64 = 6;
    let mut project = job.project.clone();
    APP_VERSION.clone_into(&mut project.app_version);
    let json = project.to_json().map_err(ExportError::Project)?;
    let total = project.duration();
    if total == 0 {
        return Err(ExportError::EmptyProject);
    }
    if total > LONGEST_HOURS * 3600 * u64::from(FRAMES_PER_SECOND) {
        return Err(ExportError::TooLong {
            hours: LONGEST_HOURS,
        });
    }
    let mut plan = sounds(&project);
    plan.retain(|sound| sound.volume > 0.0 || matches!(sound.origin, SoundOrigin::Clip(_)));
    let files = inspect_files(tools, &project, &plan, cancel)?;
    let output = OutputFiles::reserve(job.folder, "duzenleme", job.date)?;

    let (encoder, games) = with_encoder(tools, cancel, || {
        let games = play_games(&project, cancel, progress)?;
        let mut mixed = |frame| {
            progress(Progress {
                stage: Stage::Sound,
                frame,
                total: Some(total),
            });
        };
        let wav = output.wav_path();
        mix_project(tools, &plan, &files, total, wav, cancel, &mut mixed)?;
        Ok(games)
    })?;
    let keyframes = keyframes(&project, &games);
    let video = (output, keyframes.as_slice(), total);
    let writer = encode(tools, &encoder, video, cancel, progress, |sink| {
        draw_project(tools, &project, &files, cancel, sink)
    })?;
    let video = writer.finish_with(&json, |duration| script(&project, &games, duration))?;
    Ok(Export { video, encoder })
}

/// Makes sure that every file the video needs is there and still the one that was added.
fn inspect_files<'a>(
    tools: &FfmpegTools,
    project: &'a Project,
    plan: &[PlannedSound<'a>],
    cancel: &CancelToken,
) -> Result<Files<'a>, ExportError> {
    /// Every one of them starts several FFmpeg processes.
    const AT_ONCE: usize = 4;
    // Path, length when it was added, and whether its pictures are needed or its sound.
    let clips = project
        .clips()
        .iter()
        .filter_map(|clip| match &clip.source {
            Source::Video { path } => Some((path.as_str(), clip.source_frames, true)),
            Source::Simulation(_) => None,
        });
    let layers = plan.iter().filter_map(|sound| match sound.origin {
        SoundOrigin::Layer(layer) => Some((layer.path.as_str(), layer.source_frames, false)),
        SoundOrigin::Clip(_) => None,
    });
    let uses: Vec<_> = clips.chain(layers).collect();
    let mut paths: Vec<&str> = uses.iter().map(|(path, ..)| *path).collect();
    paths.sort_unstable();
    paths.dedup();

    let mut files = Files::new();
    for paths in paths.chunks(AT_ONCE) {
        let found: Vec<_> = thread::scope(|scope| {
            let threads: Vec<_> = paths
                .iter()
                .map(|path| scope.spawn(|| inspect(tools, Path::new(path), cancel)))
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap_or_else(|panic| resume_unwind(panic)))
                .collect()
        });
        for (path, file) in paths.iter().zip(found) {
            files.insert(path, file?);
        }
    }
    for (path, frames, is_clip) in uses {
        let file = &files[path];
        let has_part = if is_clip {
            file.video.is_some()
        } else {
            file.has_sound
        };
        if !has_part || file.frames != u64::from(frames) {
            return Err(ExportError::MediaChanged(file.path.clone()));
        }
    }
    Ok(files)
}

/// Plays every different game once, for its length, its texts and its burst.
fn play_games<'a>(
    project: &'a Project,
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Games<'a>, ExportError> {
    let mut games = Games::new();
    let mut before = 0;
    for clip in project.clips() {
        let Source::Simulation(config) = &clip.source else {
            continue;
        };
        if game(&games, clip).is_none() {
            let rehearsal = rehearse(config, cancel, |frame| {
                progress(Progress {
                    stage: Stage::Simulation,
                    frame: before + frame,
                    total: None,
                });
            })?;
            before += rehearsal.frames;
            games.push((config, rehearsal));
        }
        if let Some(game) = game(&games, clip)
            && u64::from(clip.end) > game.frames
        {
            return Err(ExportError::ShortGame {
                clip: clip.id,
                end: clip.end,
                frames: game.frames,
            });
        }
    }
    Ok(games)
}

/// The game that a clip shows.
pub(super) fn game<'g>(games: &'g Games, clip: &Clip) -> Option<&'g Rehearsal> {
    let Source::Simulation(config) = &clip.source else {
        return None;
    };
    games
        .iter()
        .find(|(other, _)| Arc::ptr_eq(other, config) || *other == config)
        .map(|(_, game)| game)
}
