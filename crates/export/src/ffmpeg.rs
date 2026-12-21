use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::ExportError;

/// Locations of the FFmpeg programs.
#[derive(Debug, Clone)]
pub struct FfmpegTools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl FfmpegTools {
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
        };
        for tool in [&tools.ffmpeg, &tools.ffprobe] {
            run(tool, &["-version".into()])?;
        }
        Ok(tools)
    }

    /// Runs `ffmpeg` to completion and returns its stdout.
    pub(crate) fn run_ffmpeg(&self, args: &[PathBuf]) -> Result<Vec<u8>, ExportError> {
        run(&self.ffmpeg, args)
    }

    /// Runs `ffprobe` to completion and returns its stdout.
    pub(crate) fn run_ffprobe(&self, args: &[PathBuf]) -> Result<Vec<u8>, ExportError> {
        run(&self.ffprobe, args)
    }

    /// Starts `ffmpeg` with piped stdin and stderr.
    pub(crate) fn spawn_ffmpeg(&self, args: &[PathBuf]) -> Result<Child, ExportError> {
        command(&self.ffmpeg, args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| start_error(&self.ffmpeg, source))
    }
}

/// Keeps the last lines of FFmpeg's stderr, which is where the cause of a failure is.
pub(crate) fn stderr_tail(bytes: &[u8]) -> String {
    const MAX_LINES: usize = 12;
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(MAX_LINES)..].join("\n")
}

fn run(program: &Path, args: &[PathBuf]) -> Result<Vec<u8>, ExportError> {
    let output = command(program, args)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| start_error(program, source))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(ExportError::Ffmpeg {
            stderr: stderr_tail(&output.stderr),
        })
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
