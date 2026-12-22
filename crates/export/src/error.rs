use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use sekans_audio::AudioError;
use sekans_config::ConfigError;
use sekans_project::ProjectError;
use sekans_render::RenderError;

use crate::encoder::Rejected;

/// Export failure.
///
/// `Display` gives the Turkish message shown to the user. [`detail`](Self::detail) gives the
/// raw text of the system or FFmpeg, which belongs in a log or behind a "details" button.
#[derive(Debug)]
pub enum ExportError {
    /// The settings are not usable.
    Config(ConfigError),
    /// The project of the editor is not usable.
    Project(ProjectError),
    /// The project has no clips.
    EmptyProject,
    /// The project is longer than a video can be.
    TooLong { hours: u64 },
    /// The game of a clip ends before the clip does, as it is played now.
    ShortGame { clip: u64, end: u32, frames: u64 },
    /// The sound could not be computed.
    Sound(AudioError),
    /// The graphics device is missing or failed.
    Render(RenderError),
    /// The two passes of the simulation did not have the same length.
    FrameCount { expected: u64, actual: u64 },
    /// Something panicked, most likely the graphics library after a driver crash. Holds the
    /// panic message.
    Crashed(String),
    /// `ffmpeg` or `ffprobe` could not be found.
    ToolNotFound(PathBuf),
    /// The tool exists but could not be started.
    ToolStart { tool: PathBuf, source: io::Error },
    /// FFmpeg exited with an error; `stderr` holds its last lines.
    Ffmpeg {
        cause: FfmpegFailure,
        stderr: String,
    },
    /// FFmpeg made no progress for this long and was stopped.
    Stalled { waited: Duration, stderr: String },
    /// The export was cancelled through its [`CancelToken`](crate::CancelToken).
    Cancelled,
    /// Every encoder failed its trial.
    NoEncoder(Vec<Rejected>),
    /// The audio file cannot be read.
    Audio { path: PathBuf, source: io::Error },
    /// The output already exists and is never overwritten.
    OutputExists(PathBuf),
    /// The output folder or file cannot be written.
    Output { path: PathBuf, source: io::Error },
    /// The frame buffer does not match the video size.
    FrameSize { expected: usize, actual: usize },
    /// The file was produced but does not match what was requested.
    InvalidOutput(String),
    /// A media file cannot be opened, for example because it was moved.
    MediaOpen { path: PathBuf, source: io::Error },
    /// FFmpeg cannot read the file; `detail` holds its own words.
    MediaUnsupported { path: PathBuf, detail: String },
    /// The file has neither moving pictures nor sound.
    MediaEmpty(PathBuf),
    /// The pictures stop long before the end of the file.
    MediaDamaged { path: PathBuf, seconds: f64 },
    /// The file is not the one that was inspected any more.
    MediaChanged(PathBuf),
    /// Speed outside of the supported range.
    Speed(u32),
    /// The preview copy cannot be written or read.
    Proxy { path: PathBuf, source: io::Error },
    /// The preview copy is damaged or has another format, and must be made again.
    ProxyInvalid(PathBuf),
}

/// Why FFmpeg stopped, as far as its output tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfmpegFailure {
    DiskFull,
    AccessDenied,
    Unexpected,
}

impl ExportError {
    /// Builds the error from FFmpeg's stderr text.
    pub(crate) fn ffmpeg(stderr: impl Into<String>) -> Self {
        let stderr = stderr.into();
        let cause = if stderr.contains("No space left on device") {
            FfmpegFailure::DiskFull
        } else if stderr.contains("Permission denied") {
            FfmpegFailure::AccessDenied
        } else {
            FfmpegFailure::Unexpected
        };
        Self::Ffmpeg { cause, stderr }
    }

    /// Raw technical text behind the message, if there is any.
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::Config(error) => error.detail().map(str::to_owned),
            Self::Project(error) => error.detail().map(str::to_owned),
            Self::Render(error) => Some(error.to_string()),
            Self::Crashed(message) => Some(message.clone()),
            Self::Ffmpeg { stderr, .. } | Self::Stalled { stderr, .. } if !stderr.is_empty() => {
                Some(stderr.clone())
            }
            Self::ToolStart { source, .. }
            | Self::Audio { source, .. }
            | Self::Output { source, .. }
            | Self::MediaOpen { source, .. }
            | Self::Proxy { source, .. } => Some(source.to_string()),
            Self::MediaUnsupported { detail, .. } if !detail.is_empty() => Some(detail.clone()),
            Self::NoEncoder(rejected) => Some(
                rejected
                    .iter()
                    .map(|item| format!("{}: {}", item.encoder.name(), item.reason))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        }
    }
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => error.fmt(f),
            Self::Project(error) => error.fmt(f),
            Self::EmptyProject => {
                f.write_str("Projede hiç klip yok. Önce bir video veya simülasyon ekleyin.")
            }
            Self::TooLong { hours } => write!(
                f,
                "Proje çok uzun: bir video en çok {hours} saat sürebilir."
            ),
            Self::ShortGame { clip, end, frames } => write!(
                f,
                "Klip {clip} oyunun {end}. karesine kadar sürüyor, ama oyun artık {frames} karede \
                 bitiyor. Klibi silip oyunu yeniden ekleyin."
            ),
            Self::Sound(error) => error.fmt(f),
            Self::Render(
                RenderError::NoAdapter(_)
                | RenderError::Device(_)
                | RenderError::UnsupportedBackend(_),
            ) => f.write_str(
                "Uygun bir ekran kartı bulunamadı veya açılamadı. Ekran kartı sürücüsünü \
                 güncelleyip yeniden deneyin.",
            ),
            Self::Render(_) => f.write_str(
                "Ekran kartı çizim sırasında yanıt vermedi. Yeniden deneyin; sorun sürerse \
                 bilgisayarı yeniden başlatın.",
            ),
            Self::FrameCount { expected, actual } => write!(
                f,
                "Video üretilemedi: {expected} kare bekleniyordu, {actual} kare çizildi."
            ),
            Self::Crashed(_) => f.write_str(
                "Video üretimi beklenmedik biçimde durdu, ekran kartı sürücüsü çökmüş olabilir. \
                 Yeniden deneyin.",
            ),
            Self::ToolNotFound(tool) => write!(
                f,
                "FFmpeg bulunamadı ({}). PowerShell'de \"winget install Gyan.FFmpeg\" \
                 komutunu çalıştırıp uygulamayı yeniden açın.",
                tool.display()
            ),
            Self::ToolStart { tool, source } => {
                write!(
                    f,
                    "{} başlatılamadı: {}.",
                    tool.display(),
                    io_reason(source)
                )
            }
            Self::Ffmpeg { cause, .. } => f.write_str(match cause {
                FfmpegFailure::DiskFull => "Disk dolu, video yazılamadı. Yer açıp yeniden deneyin.",
                FfmpegFailure::AccessDenied => {
                    "FFmpeg bir dosyaya erişemedi: erişim izni yok. Başka bir klasör seçin."
                }
                FfmpegFailure::Unexpected => "FFmpeg beklenmedik biçimde kapandı.",
            }),
            Self::Stalled { waited, .. } => write!(
                f,
                "FFmpeg {} saniye boyunca ilerlemedi ve kapatıldı. Yeniden deneyin; sorun \
                 sürerse bilgisayarı yeniden başlatın.",
                waited.as_secs()
            ),
            Self::Cancelled => f.write_str("Video üretimi iptal edildi."),
            Self::NoEncoder(rejected) => {
                write!(f, "Çalışan bir video kodlayıcı bulunamadı.")?;
                for item in rejected {
                    write!(f, " {item}")?;
                }
                Ok(())
            }
            Self::Audio { path, source } => write!(
                f,
                "Ses dosyası okunamadı: {}. {}",
                io_reason(source),
                path.display()
            ),
            Self::OutputExists(path) => write!(
                f,
                "Bu dosya zaten var, üzerine yazılmadı: {}",
                path.display()
            ),
            Self::Output { path, source } => {
                let reason = match source.kind() {
                    io::ErrorKind::PermissionDenied => "bu klasöre yazma izni yok",
                    _ => io_reason(source),
                };
                write!(f, "Video yazılamadı: {reason}. {}", path.display())
            }
            Self::FrameSize { expected, actual } => write!(
                f,
                "Kare boyutu yanlış: {expected} bayt bekleniyordu, {actual} bayt geldi."
            ),
            Self::InvalidOutput(detail) => {
                write!(f, "Üretilen video beklenen özelliklerde değil: {detail}")
            }
            Self::MediaOpen { path, source } if source.kind() == io::ErrorKind::NotFound => write!(
                f,
                "Dosya bulunamadı; taşınmış, adı değişmiş veya silinmiş olabilir: {}",
                path.display()
            ),
            Self::MediaOpen { path, source } => {
                write!(
                    f,
                    "Dosya açılamadı: {}. {}",
                    io_reason(source),
                    path.display()
                )
            }
            Self::MediaUnsupported { path, .. } => write!(
                f,
                "Bu dosya okunamıyor; bozuk veya desteklenmeyen bir biçimde: {}",
                path.display()
            ),
            Self::MediaEmpty(path) => write!(
                f,
                "Bu dosyada oynatılabilir video veya ses yok: {}",
                path.display()
            ),
            Self::MediaDamaged { path, seconds } => write!(
                f,
                "Video dosyası bozuk, {seconds:.1}. saniyeden sonrası okunamıyor: {}",
                path.display()
            ),
            Self::MediaChanged(path) => write!(
                f,
                "Dosya eklendikten sonra değişmiş, yeniden ekleyin: {}",
                path.display()
            ),
            Self::Speed(percent) => write!(
                f,
                "Hız yüzde 25 ile yüzde 400 arasında olabilir, yüzde {percent} olamaz."
            ),
            Self::Proxy { path, source } => write!(
                f,
                "Önizleme kopyası yazılamadı veya okunamadı: {}. {}",
                io_reason(source),
                path.display()
            ),
            Self::ProxyInvalid(path) => write!(
                f,
                "Önizleme kopyası bozuk veya eski, yeniden hazırlanmalı: {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::Project(error) => Some(error),
            Self::Sound(error) => Some(error),
            Self::Render(error) => Some(error),
            Self::ToolStart { source, .. }
            | Self::Audio { source, .. }
            | Self::Output { source, .. }
            | Self::MediaOpen { source, .. }
            | Self::Proxy { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<RenderError> for ExportError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}

fn io_reason(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "erişim izni yok",
        io::ErrorKind::StorageFull => "disk dolu",
        io::ErrorKind::NotFound => "dosya veya klasör bulunamadı",
        io::ErrorKind::ReadOnlyFilesystem => "disk yazmaya karşı korumalı",
        _ => "beklenmeyen bir dosya hatası oluştu",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_ffmpeg_failures_get_a_turkish_reason() {
        let full = "[out#0/mp4] Error writing trailer: No space left on device";
        let denied = "Error opening output C:\\x.mp4: Permission denied";
        for (stderr, message) in [
            (full, "Disk dolu"),
            (denied, "erişim izni yok"),
            ("Conversion failed!", "beklenmedik biçimde kapandı"),
        ] {
            let error = ExportError::ffmpeg(stderr);
            assert!(error.to_string().contains(message), "{error}");
            assert!(!error.to_string().contains(stderr));
            assert_eq!(error.detail().as_deref(), Some(stderr));
        }
    }

    #[test]
    fn a_stall_names_the_time_and_keeps_the_detail() {
        let error = ExportError::Stalled {
            waited: Duration::from_millis(30_020),
            stderr: "sürücü".into(),
        };
        assert!(error.to_string().contains("30 saniye boyunca ilerlemedi"));
        assert_eq!(error.detail().as_deref(), Some("sürücü"));
    }

    #[test]
    fn a_full_disk_is_named_when_creating_the_file_fails() {
        let error = ExportError::Output {
            path: "video.mp4".into(),
            source: io::ErrorKind::StorageFull.into(),
        };
        assert!(error.to_string().contains("disk dolu"), "{error}");
    }
}
