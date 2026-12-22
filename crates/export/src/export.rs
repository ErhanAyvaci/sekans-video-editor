use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::thread;

use sekans_audio::{Score, mix, write_wav};
use sekans_config::{APP_VERSION, ProjectConfig};

use crate::draw::{Rehearsal, draw_frames, mode_name, rehearse};
use crate::stream::{Sink, stream};
use crate::{
    CancelToken, EncoderChoice, ExportError, ExportedVideo, FfmpegTools, Mp4Writer, OutputDate,
    OutputFiles, VideoSpec, select_encoder,
};

/// What to export and where to.
#[derive(Debug, Clone, Copy)]
pub struct ExportJob<'a> {
    /// The seed is used as it is. `app_version` is replaced with the running version.
    pub config: &'a ProjectConfig,
    /// Created if needed. See [`default_folder`].
    pub folder: &'a Path,
    /// Part of the file name.
    pub date: OutputDate,
}

/// A finished export.
#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    pub video: ExportedVideo,
    /// Encoder in use and why others were not.
    pub encoder: EncoderChoice,
}

/// How far an export has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub stage: Stage,
    /// Finished frames in this stage.
    pub frame: u64,
    /// Number of frames in the video. Unknown until the end of [`Stage::Simulation`].
    pub total: Option<u64>,
}

/// Steps of an export in their order. `Display` gives the Turkish name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The game is played without pictures to find its events and its length.
    Simulation,
    Sound,
    /// Frames are drawn and encoded. Takes almost all of the time.
    Video,
    /// FFmpeg completes the file, which is then verified.
    Finishing,
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Simulation => "Oyun hesaplanıyor",
            Self::Sound => "Ses hazırlanıyor",
            Self::Video => "Video üretiliyor",
            Self::Finishing => "Dosya tamamlanıyor",
        })
    }
}

/// `Sekans` in the user's video folder, or `None` if the system has no such folder.
pub fn default_folder() -> Option<PathBuf> {
    dirs::video_dir().map(|folder| folder.join("Sekans"))
}

/// Produces the MP4, JSON and script file of a config.
///
/// Blocks until the video is ready, so the app calls it on a thread of its own. `progress` is
/// called after every frame, partly from other threads, and should return quickly.
///
/// After an error or a cancelled export no files and no FFmpeg process are left. A crash of the
/// graphics driver, which makes the graphics library panic, is an error as well.
pub fn export_video(
    tools: &FfmpegTools,
    job: ExportJob,
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Export, ExportError> {
    caught(|| run(tools, job, cancel, progress))
}

/// Turns a panic into an error. Nothing that `export` changes may be used again after one.
pub(crate) fn caught<T>(export: impl FnOnce() -> Result<T, ExportError>) -> Result<T, ExportError> {
    catch_unwind(AssertUnwindSafe(export))
        .unwrap_or_else(|panic| Err(ExportError::Crashed(panic_text(&*panic))))
}

fn run(
    tools: &FfmpegTools,
    job: ExportJob,
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Export, ExportError> {
    let config = ProjectConfig {
        app_version: APP_VERSION.to_owned(),
        ..job.config.clone()
    };
    // Reports bad settings and an unusable folder before any work is done.
    let json = config.to_json().map_err(ExportError::Config)?;
    let output = OutputFiles::reserve(job.folder, mode_name(&config), job.date)?;

    // The trial takes seconds, most of them waiting for the driver.
    let (encoder, rehearsal) = with_encoder(tools, cancel, || {
        prepare(&config, output.wav_path(), cancel, progress)
    })?;
    let keys = &rehearsal.keyframes;
    let video = (output, keys.as_slice(), rehearsal.frames);
    let writer = encode(tools, &encoder, video, cancel, progress, |sink| {
        draw_frames(&config, cancel, sink)
    })?;
    let video = writer.finish(&json, &rehearsal.texts)?;
    Ok(Export { video, encoder })
}

/// Looks for an encoder while `prepare` runs.
pub(crate) fn with_encoder<T>(
    tools: &FfmpegTools,
    cancel: &CancelToken,
    prepare: impl FnOnce() -> Result<T, ExportError>,
) -> Result<(EncoderChoice, T), ExportError> {
    thread::scope(|scope| {
        let encoder = scope.spawn(|| select_encoder(tools, VideoSpec::SHORTS, cancel));
        let prepared = prepare();
        let encoder = encoder.join().unwrap_or_else(|panic| resume_unwind(panic));
        Ok((encoder?, prepared?))
    })
}

/// Encodes the frames of `draw`, which returns their number. The sound must be there already.
/// `video` is where to, the seconds of extra key frames and the expected number of frames.
pub(crate) fn encode(
    tools: &FfmpegTools,
    encoder: &EncoderChoice,
    (output, keyframes, total): (OutputFiles, &[f64], u64),
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
    draw: impl FnOnce(Sink) -> Result<u64, ExportError>,
) -> Result<Mp4Writer, ExportError> {
    let mut report = |stage, frame| {
        progress(Progress {
            stage,
            frame,
            total: Some(total),
        });
    };
    report(Stage::Video, 0);
    let spec = VideoSpec::SHORTS;
    let writer =
        Mp4Writer::start_with_keyframes(tools, encoder.encoder, spec, output, keyframes, cancel)?;
    let (writer, drawn) = stream(writer, |frame| report(Stage::Video, frame), draw)?;
    if drawn != total {
        return Err(ExportError::FrameCount {
            expected: total,
            actual: drawn,
        });
    }
    report(Stage::Finishing, total);
    Ok(writer)
}

/// Plays the game once without pictures and writes its sound.
fn prepare(
    config: &ProjectConfig,
    wav: &Path,
    cancel: &CancelToken,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Rehearsal, ExportError> {
    let rehearsal = rehearse(config, cancel, |frame| {
        progress(Progress {
            stage: Stage::Simulation,
            frame,
            total: None,
        });
    })?;
    progress(Progress {
        stage: Stage::Sound,
        frame: 0,
        total: Some(rehearsal.frames),
    });
    let score = Score::from_events(&rehearsal.events, rehearsal.duration);
    let sound = mix(&config.sound, &score).map_err(ExportError::Sound)?;
    write_wav(wav, &sound).map_err(|source| ExportError::Output {
        path: wav.to_path_buf(),
        source,
    })?;
    Ok(rehearsal)
}

pub(crate) fn panic_text(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("unknown panic")
        .to_owned()
}
