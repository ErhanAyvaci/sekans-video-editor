use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::encoder::Rejected;

/// Export failure. `Display` gives the Turkish message shown to the user.
#[derive(Debug)]
pub enum ExportError {
    /// `ffmpeg` or `ffprobe` could not be found.
    ToolNotFound(PathBuf),
    /// The tool exists but could not be started.
    ToolStart { tool: PathBuf, source: io::Error },
    /// FFmpeg exited with an error; `stderr` holds its last lines.
    Ffmpeg { stderr: String },
    /// Every encoder failed its trial.
    NoEncoder(Vec<Rejected>),
    /// The output already exists and is never overwritten.
    OutputExists(PathBuf),
    /// The output folder or file cannot be written.
    Output { path: PathBuf, source: io::Error },
    /// The frame buffer does not match the video size.
    FrameSize { expected: usize, actual: usize },
    /// The file was produced but does not match what was requested.
    InvalidOutput(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ToolNotFound(tool) => write!(
                f,
                "FFmpeg bulunamadı ({}). PowerShell'de \"winget install Gyan.FFmpeg\" \
                 komutunu çalıştırıp uygulamayı yeniden açın.",
                tool.display()
            ),
            Self::ToolStart { tool, source } => {
                write!(f, "{} başlatılamadı: {source}", tool.display())
            }
            Self::Ffmpeg { stderr } if stderr.is_empty() => {
                write!(f, "FFmpeg açıklama vermeden durdu.")
            }
            Self::Ffmpeg { stderr } => write!(f, "FFmpeg hata verdi: {stderr}"),
            Self::NoEncoder(rejected) => {
                write!(f, "Çalışan bir video kodlayıcı bulunamadı.")?;
                for item in rejected {
                    write!(f, " {item}")?;
                }
                Ok(())
            }
            Self::OutputExists(path) => write!(
                f,
                "Bu dosya zaten var, üzerine yazılmadı: {}",
                path.display()
            ),
            Self::Output { path, source } => {
                write!(f, "Buraya yazılamıyor: {} ({source})", path.display())
            }
            Self::FrameSize { expected, actual } => write!(
                f,
                "Kare boyutu yanlış: {expected} bayt bekleniyordu, {actual} bayt geldi."
            ),
            Self::InvalidOutput(detail) => {
                write!(f, "Üretilen video beklenen özelliklerde değil: {detail}")
            }
        }
    }
}

impl std::error::Error for ExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ToolStart { source, .. } | Self::Output { source, .. } => Some(source),
            _ => None,
        }
    }
}
