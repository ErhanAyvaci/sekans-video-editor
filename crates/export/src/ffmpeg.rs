use std::io;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::process::{Mode, Process};
use crate::{CancelToken, ExportError};

/// Held while a program is being started.
static STARTING: Mutex<()> = Mutex::new(());

/// Locations of the FFmpeg programs.
#[derive(Debug, Clone)]
pub struct FfmpegTools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    stall_limit: Duration,
}

impl FfmpegTools {
    /// How long FFmpeg may go without any progress before it is stopped. A slow encoder still
    /// takes in data or finishes a frame every few seconds.
    pub const STALL_LIMIT: Duration = Duration::from_secs(30);

    /// Uses `ffmpeg` and `ffprobe` from `PATH` and checks that both start.
    pub fn from_path() -> Result<Self, ExportError> {
        Self::new("ffmpeg", "ffprobe")
    }

    /// Uses the given programs and checks that both start.
    pub fn new(
        ffmpeg: impl Into<PathBuf>,
        ffprobe: impl Into<PathBuf>,
    ) -> Result<Self, ExportError> {
        let tools = Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
            stall_limit: Self::STALL_LIMIT,
        };
        // Starting one of them can take a second, so both are started at once.
        let check = |tool| tools.run(tool, &["-version".into()], &CancelToken::new());
        let (ffmpeg, ffprobe) = thread::scope(|scope| {
            let ffprobe = scope.spawn(|| check(&tools.ffprobe));
            let ffmpeg = check(&tools.ffmpeg);
            (ffmpeg, ffprobe.join())
        });
        ffmpeg?;
        ffprobe.unwrap_or_else(|panic| resume_unwind(panic))?;
        Ok(tools)
    }

    /// Replaces [`STALL_LIMIT`](Self::STALL_LIMIT).
    pub fn with_stall_limit(mut self, limit: Duration) -> Self {
        self.stall_limit = limit;
        self
    }

    /// Runs `ffmpeg` to completion and returns its stdout.
    pub(crate) fn run_ffmpeg(
        &self,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, ExportError> {
        self.run(&self.ffmpeg, args, cancel)
    }

    /// Runs `ffprobe` to completion and returns its stdout.
    pub(crate) fn run_ffprobe(
        &self,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, ExportError> {
        self.run(&self.ffprobe, args, cancel)
    }

    /// Starts `ffmpeg` for streaming. `args` must send the progress report to stdout.
    pub(crate) fn stream_ffmpeg(
        &self,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Process, ExportError> {
        self.start(&self.ffmpeg, args, Mode::Stream, cancel)
    }

    /// Starts `ffmpeg` with its data on stdout, for [`Process::take_output`].
    pub(crate) fn read_ffmpeg(
        &self,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Process, ExportError> {
        self.start(&self.ffmpeg, args, Mode::Read, cancel)
    }

    /// Starts `ffprobe` with its report on stdout, for [`Process::take_output`].
    pub(crate) fn read_ffprobe(
        &self,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Process, ExportError> {
        self.start(&self.ffprobe, args, Mode::Read, cancel)
    }

    /// Starts `ffmpeg` to turn the data on stdin into data on stdout.
    pub(crate) fn filter_ffmpeg(
        &self,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Process, ExportError> {
        self.start(&self.ffmpeg, args, Mode::Filter, cancel)
    }

    fn run(
        &self,
        program: &Path,
        args: &[PathBuf],
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, ExportError> {
        self.start(program, args, Mode::Query, cancel)?
            .wait(Duration::ZERO)
    }

    fn start(
        &self,
        program: &Path,
        args: &[PathBuf],
        mode: Mode,
        cancel: &CancelToken,
    ) -> Result<Process, ExportError> {
        // Windows takes up to a second to start FFmpeg and starts one program at a time. Whoever
        // is cancelled in the queue must not have its turn.
        let _turn = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        Process::spawn(command(program, args), mode, cancel, self.stall_limit)
            .map_err(|source| start_error(program, source))
    }
}

fn command(program: &Path, args: &[PathBuf]) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without this the desktop app would flash a console window for each call.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn start_error(tool: &Path, source: io::Error) -> ExportError {
    if source.kind() == io::ErrorKind::NotFound {
        ExportError::ToolNotFound(tool.to_path_buf())
    } else {
        ExportError::ToolStart {
            tool: tool.to_path_buf(),
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_starts_that_was_cancelled_while_it_waited_for_its_turn() {
        let tools = FfmpegTools {
            ffmpeg: "there is no such program".into(),
            ffprobe: "there is no such program".into(),
            stall_limit: FfmpegTools::STALL_LIMIT,
        };
        let cancel = CancelToken::new();
        thread::scope(|scope| {
            let turn = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
            let waiting = scope.spawn(|| tools.run_ffmpeg(&[], &cancel));
            thread::sleep(Duration::from_millis(50));
            cancel.cancel();
            drop(turn);
            // Starting it would be another error.
            let result = waiting.join().unwrap();
            assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
        });
    }
}
