//! Finds out how long a new clip or sound is, on a thread of its own.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
};

use sekans_config::ProjectConfig;
use sekans_export::CancelToken;
use sekans_project::SoundKind;
use sekans_sim::Simulation;

use super::workshop::Workshop;
use crate::trial;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Video,
    Sound(SoundKind),
}

/// Asks for files and looks into them. All functions may take long and never run on the thread of
/// the interface.
pub trait Files: Send + Sync {
    /// `None` when the user chose nothing.
    fn choose(&self, kind: FileKind) -> Option<PathBuf>;

    /// Length in frames of a 60 FPS video, or a Turkish message. May stop early with any result
    /// once `cancel` is set.
    fn inspect(&self, kind: FileKind, path: &Path, cancel: &CancelToken) -> Result<u32, String>;

    /// Whether the file is there.
    fn exists(&self, path: &Path) -> bool;
}

/// The dialog of Windows and the files of this computer.
pub struct SystemFiles {
    /// In front of the window, which waits for it.
    dialog: rfd::FileDialog,
    workshop: Arc<Workshop>,
}

impl SystemFiles {
    pub fn new(cc: &eframe::CreationContext<'_>, workshop: Arc<Workshop>) -> Self {
        Self {
            workshop,
            dialog: rfd::FileDialog::new().set_parent(cc),
        }
    }
}

impl Files for SystemFiles {
    fn choose(&self, kind: FileKind) -> Option<PathBuf> {
        let (title, name, endings): (_, _, &[&str]) = match kind {
            FileKind::Video => ("Video seç", "Videolar", &["mp4", "mov", "mkv", "webm"]),
            FileKind::Sound(kind) => (
                match kind {
                    SoundKind::Music => "Müzik seç",
                    SoundKind::Voice => "Ses kaydı seç",
                },
                "Sesler",
                &["mp3", "wav", "m4a", "aac", "ogg", "flac"],
            ),
        };
        if trial::is_in_background() {
            trial::note(&format!("not shown: {title}"));
            return None;
        }
        let dialog = self.dialog.clone().set_title(title);
        dialog.add_filter(name, endings).pick_file()
    }

    fn inspect(&self, kind: FileKind, path: &Path, cancel: &CancelToken) -> Result<u32, String> {
        self.workshop.length(kind, path, cancel)
    }

    fn exists(&self, path: &Path) -> bool {
        path.is_file()
    }
}

/// Something for the project, now that its length is known.
#[derive(Debug, PartialEq)]
pub enum Found {
    Game(Arc<ProjectConfig>, u32),
    File(FileKind, String, u32),
    /// Missing files: where they were, and where they are now.
    Links(Vec<(String, String, u32)>),
}

/// `Ok(None)` when there is nothing to add and nothing to say.
pub type Outcome = Result<Option<Found>, String>;

/// A search that runs. Dropping it cancels it.
pub struct Search {
    /// What the user waits for.
    pub name: &'static str,
    outcome: Receiver<Outcome>,
    cancel: CancelToken,
    thread: Option<JoinHandle<()>>,
}

impl Search {
    /// Plays the whole game without drawing it.
    pub fn game(config: ProjectConfig) -> Self {
        Self::start("Oyun hazırlanıyor...", move |cancel| {
            let frames = count_frames(&config, cancel)?;
            Ok(frames.map(|frames| Found::Game(Arc::new(config), frames)))
        })
    }

    pub fn file(kind: FileKind, files: Arc<dyn Files>) -> Self {
        Self::start("Dosya hazırlanıyor...", move |cancel| {
            let Some(path) = files.choose(kind) else {
                return Ok(None);
            };
            let frames = files.inspect(kind, &path, cancel)?;
            Ok(Some(Found::File(kind, into_text(path)?, frames)))
        })
    }

    pub fn start(
        name: &'static str,
        work: impl FnOnce(&CancelToken) -> Outcome + Send + 'static,
    ) -> Self {
        let (sender, outcome) = mpsc::channel();
        let cancel = CancelToken::new();
        let token = cancel.clone();
        // Without a thread the sender is dropped, which `outcome` reports.
        let thread = thread::Builder::new()
            .name("search".to_owned())
            .spawn(move || {
                let _ = sender.send(work(&token));
            });
        Self {
            name,
            outcome,
            cancel,
            thread: thread.ok(),
        }
    }

    /// Cancels it. The thread ends a moment later.
    pub fn stop(mut self) -> Option<JoinHandle<()>> {
        self.thread.take()
    }

    /// Returns at once: `None` while it runs.
    pub fn outcome(&self) -> Option<Outcome> {
        match self.outcome.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("Eklenemedi: beklenmeyen bir hata oldu.".to_owned()))
            }
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Projects store paths as text.
pub fn into_text(path: PathBuf) -> Result<String, String> {
    let text = path.into_os_string().into_string();
    text.map_err(|_| "Dosyanın adı okunamıyor; adını değiştirip yeniden dene.".to_owned())
}

/// `None` when it was cancelled.
fn count_frames(config: &ProjectConfig, cancel: &CancelToken) -> Result<Option<u32>, String> {
    let mut simulation = Simulation::from_config(config).map_err(|errors| {
        let first = errors.first().map(ToString::to_string);
        format!("Oyun eklenemedi. {}", first.unwrap_or_default())
    })?;
    let mut events = Vec::new();
    while !simulation.is_finished() {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        simulation.advance_frame(&mut events);
        events.clear();
    }
    u32::try_from(simulation.frame())
        .map(Some)
        .map_err(|_| "Oyun eklenemeyecek kadar uzun.".to_owned())
}

#[cfg(test)]
pub mod tests {
    use std::time::Duration;

    use super::*;

    /// A user who always chooses the same file.
    pub struct FakeFiles {
        pub path: Option<&'static str>,
        pub frames: Result<u32, &'static str>,
    }

    impl Files for FakeFiles {
        fn choose(&self, _: FileKind) -> Option<PathBuf> {
            self.path.map(PathBuf::from)
        }

        fn inspect(&self, _: FileKind, _: &Path, cancel: &CancelToken) -> Result<u32, String> {
            // A file without frames is never done.
            while self.frames == Ok(0) && !cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(1));
            }
            self.frames.map_err(str::to_owned)
        }

        fn exists(&self, _: &Path) -> bool {
            true
        }
    }

    fn wait(search: &Search) -> Outcome {
        for _ in 0..12_000 {
            if let Some(outcome) = search.outcome() {
                return outcome;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("no outcome");
    }

    #[test]
    fn a_game_is_as_long_as_its_video() {
        let config = ProjectConfig::default();
        let mut simulation = Simulation::from_config(&config).unwrap();
        while !simulation.is_finished() {
            simulation.advance_frame(&mut Vec::new());
        }
        let search = Search::game(config.clone());
        let frames = u32::try_from(simulation.frame()).unwrap();
        assert_eq!(
            wait(&search),
            Ok(Some(Found::Game(Arc::new(config), frames)))
        );
    }

    #[test]
    fn a_cancelled_game_is_not_counted() {
        let cancel = CancelToken::new();
        cancel.cancel();
        let frames = count_frames(&ProjectConfig::default(), &cancel);
        assert_eq!(frames, Ok(None));
    }

    #[test]
    fn a_crash_is_reported() {
        let search = Search::start("", |_| std::panic::panic_any(()));
        assert!(wait(&search).unwrap_err().contains("beklenmeyen"));
    }
}
