//! One export on a thread of its own.

use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
};

use sekans_export::{CancelToken, ExportError, FfmpegFailure, Progress};
use sekans_render::RenderError;

use crate::{error_report, threads::wait_for};

/// A finished video, as far as the user is concerned.
#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub mp4: PathBuf,
    pub seconds: f64,
    /// The texts of the video, as in the file next to it.
    pub script: String,
    /// Something that was not as usual.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    Cancelled,
    Problem(Problem),
}

/// Why there is no video.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// Turkish, with what helps.
    pub message: String,
    /// Raw technical text.
    pub detail: Option<String>,
    /// Something to be typed into PowerShell.
    pub command: Option<&'static str>,
    /// Every other video would fail as well, until the user does something about it.
    pub is_shared: bool,
}

const INSTALL_FFMPEG: &str = "winget install Gyan.FFmpeg";

impl From<ExportError> for Failure {
    fn from(error: ExportError) -> Self {
        let (message, command) = match &error {
            ExportError::Cancelled => return Self::Cancelled,
            ExportError::ToolNotFound(_) => (
                format!(
                    "Video üretmek için FFmpeg adlı ücretsiz program gerekiyor, ama bu \
                     bilgisayarda bulunamadı. Kurmak için:\n\
                     1. “Komutu kopyala”ya bas ({INSTALL_FFMPEG}).\n\
                     2. Başlat menüsüne PowerShell yazıp aç; sağ tıklayarak yapıştır, Enter'a \
                     bas ve bitmesini bekle.\n\
                     3. Sekans'ı kapatıp yeniden aç."
                ),
                Some(INSTALL_FFMPEG),
            ),
            _ => (error.to_string(), None),
        };
        Self::Problem(Problem {
            message,
            detail: error.detail(),
            command,
            is_shared: is_shared(&error),
        })
    }
}

/// Whether the reason lies in the computer rather than in this one video.
pub fn is_shared(error: &ExportError) -> bool {
    match error {
        ExportError::ToolNotFound(_)
        | ExportError::ToolStart { .. }
        | ExportError::NoEncoder(_)
        | ExportError::Output { .. }
        | ExportError::Ffmpeg {
            cause: FfmpegFailure::DiskFull | FfmpegFailure::AccessDenied,
            ..
        }
        | ExportError::Render(
            RenderError::NoAdapter(_) | RenderError::Device(_) | RenderError::UnsupportedBackend(_),
        ) => true,
        ExportError::Audio { source, .. } | ExportError::Proxy { source, .. } => {
            source.kind() == io::ErrorKind::StorageFull
        }
        _ => false,
    }
}

pub type Outcome = Result<Video, Failure>;
/// Produces one video. Called on a thread of its own, may panic.
pub type Work = Box<dyn FnOnce(&CancelToken, &mut (dyn FnMut(Progress) + Send)) -> Outcome + Send>;

/// Dropping it cancels the export and waits until nothing is left of it.
pub struct Job {
    cancel: CancelToken,
    progress: Arc<Mutex<Option<Progress>>>,
    outcome: Receiver<Outcome>,
    /// `None` once it was waited for.
    thread: Option<JoinHandle<()>>,
}

impl Job {
    /// `wake` is called at the end.
    pub fn start(work: Work, wake: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let cancel = CancelToken::new();
        let progress = Arc::new(Mutex::new(None));
        let (sender, outcome) = mpsc::channel();
        let (token, shared) = (cancel.clone(), progress.clone());
        let thread = thread::Builder::new()
            .name("export".to_owned())
            .spawn(move || {
                let mut report = |now| {
                    *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
                };
                let outcome = error_report::catch(|| work(&token, &mut report))
                    .unwrap_or_else(|panic| Err(ExportError::Crashed(panic).into()));
                // Nobody listens any more when the application closes.
                let _ = sender.send(outcome);
                wake();
            })?;
        Ok(Self {
            cancel,
            progress,
            outcome,
            thread: Some(thread),
        })
    }

    pub fn progress(&self) -> Option<Progress> {
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns at once; the outcome follows.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// The outcome, once the export is over.
    pub fn outcome(&self) -> Option<Outcome> {
        match self.outcome.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                let reason = "the export thread is gone".to_owned();
                Some(Err(ExportError::Crashed(reason).into()))
            }
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
        wait_for(self.thread.take());
    }
}

#[cfg(test)]
mod tests {
    use std::{
        panic,
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    use super::*;

    fn wait(job: &Job) -> Outcome {
        for _ in 0..4000 {
            if let Some(outcome) = job.outcome() {
                return outcome;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the export does not end");
    }

    #[test]
    fn a_panic_becomes_a_problem_with_its_text() {
        let work: Work = Box::new(|_, _| panic!("device lost"));
        let job = Job::start(work, || {}).unwrap();
        let Err(Failure::Problem(problem)) = wait(&job) else {
            panic!("no problem");
        };
        assert!(problem.message.contains("beklenmedik"));
        assert_eq!(problem.detail.as_deref(), Some("device lost"));
    }

    #[test]
    fn dropping_waits_until_everything_is_cleaned_up() {
        let is_clean = Arc::new(AtomicBool::new(false));
        let cleaned = is_clean.clone();
        let work: Work = Box::new(move |cancel, _| {
            while !cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(100));
            cleaned.store(true, Ordering::SeqCst);
            Err(Failure::Cancelled)
        });
        drop(Job::start(work, || {}).unwrap());
        assert!(is_clean.load(Ordering::SeqCst));
    }

    #[test]
    fn a_missing_ffmpeg_is_explained_step_by_step() {
        let Failure::Problem(problem) = ExportError::ToolNotFound("ffmpeg".into()).into() else {
            panic!("no problem");
        };
        assert_eq!(problem.command, Some("winget install Gyan.FFmpeg"));
        for part in ["winget install Gyan.FFmpeg", "PowerShell", "yeniden aç"] {
            assert!(problem.message.contains(part), "{part}");
        }
    }

    #[test]
    fn only_problems_of_the_computer_concern_every_video() {
        let output = |kind: io::ErrorKind| ExportError::Output {
            path: "C:/Videolar".into(),
            source: kind.into(),
        };
        let ffmpeg = |cause| ExportError::Ffmpeg {
            cause,
            stderr: String::new(),
        };
        for error in [
            ExportError::ToolNotFound("ffmpeg".into()),
            output(io::ErrorKind::StorageFull),
            output(io::ErrorKind::NotFound),
            ffmpeg(FfmpegFailure::DiskFull),
        ] {
            assert!(is_shared(&error), "{error:?}");
        }
        let gone = ExportError::MediaOpen {
            path: "tatil.mp4".into(),
            source: io::ErrorKind::NotFound.into(),
        };
        for error in [
            gone,
            ExportError::Crashed("driver".to_owned()),
            ffmpeg(FfmpegFailure::Unexpected),
        ] {
            assert!(!is_shared(&error), "{error:?}");
        }
    }
}
