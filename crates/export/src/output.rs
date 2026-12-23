use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use chrono::{Datelike, Local};

use crate::ExportError;

/// Date in the file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl OutputDate {
    /// Today in the time zone of the computer.
    pub fn today() -> Self {
        let today = Local::now().date_naive();
        Self {
            // Neither can fail for a real date.
            year: u16::try_from(today.year()).unwrap_or(0),
            month: today.month() as u8,
            day: today.day() as u8,
        }
    }
}

impl fmt::Display for OutputDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// The names of one export, reserved until it is published or dropped.
///
/// While the export runs only `<name>.partial.mp4` and `<name>.partial.wav` exist. Dropping
/// this deletes them, so an error, a cancelled export or a panic leaves nothing behind.
#[derive(Debug)]
pub struct OutputFiles {
    names: PublishedFiles,
    video: OwnedFile,
    audio: OwnedFile,
}

/// The files of a finished export. They share one name and differ in the ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedFiles {
    pub mp4: PathBuf,
    pub json: PathBuf,
    /// `_replikler.txt`
    pub script: PathBuf,
}

impl PublishedFiles {
    fn any_exists(&self) -> Result<bool, ExportError> {
        for path in [&self.mp4, &self.json, &self.script] {
            match retry(|| fs::symlink_metadata(path)) {
                Ok(_) => return Ok(true),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(output_error(path, source)),
            }
        }
        Ok(false)
    }
}

impl OutputFiles {
    /// Reserves the first free `<mode>_<date>_<number>` in `folder`, which is created if needed.
    ///
    /// A number is skipped if any of its files exists. Exports that run at the same time, also
    /// in different processes, get different numbers.
    ///
    /// # Panics
    ///
    /// If `mode` has anything but letters, digits and hyphens.
    pub fn reserve(folder: &Path, mode: &str, date: OutputDate) -> Result<Self, ExportError> {
        const LAST_NUMBER: u32 = 99_999;
        assert!(
            !mode.is_empty() && mode.chars().all(|c| c.is_alphanumeric() || c == '-'),
            "mode name does not fit in a file name: {mode:?}"
        );
        // Absolute paths cannot be mistaken for an FFmpeg option or protocol.
        let folder = std::path::absolute(folder).map_err(|source| output_error(folder, source))?;
        fs::create_dir_all(&folder).map_err(|source| output_error(&folder, source))?;

        for number in 1..=LAST_NUMBER {
            let name = |ending: &str| folder.join(format!("{mode}_{date}_{number:03}{ending}"));
            let names = PublishedFiles {
                mp4: name(".mp4"),
                json: name(".json"),
                script: name("_replikler.txt"),
            };
            if names.any_exists()? {
                continue;
            }
            // Creating this file is the reservation.
            let Some(video) = OwnedFile::reserve(name(".partial.mp4"))? else {
                continue;
            };
            // Another export may have published this number between the two steps above. It
            // gives up its reservation last, so its files are certain to be seen now.
            if names.any_exists()? {
                continue;
            }
            let Some(audio) = OwnedFile::reserve(name(".partial.wav"))? else {
                continue;
            };
            return Ok(Self {
                names,
                video,
                audio,
            });
        }
        Err(ExportError::OutputExists(folder))
    }

    /// Where the caller writes the sound of the video, replacing the empty file there.
    pub fn wav_path(&self) -> &Path {
        &self.audio.path
    }

    /// Where FFmpeg writes the video.
    pub(crate) fn video_path(&self) -> &Path {
        &self.video.path
    }

    /// Writes the text files and gives the video its real name. Either all three files appear
    /// or none, and nothing that exists is replaced.
    pub(crate) fn publish(
        mut self,
        json: &str,
        script: &str,
    ) -> Result<PublishedFiles, ExportError> {
        let mut json = OwnedFile::create(&self.names.json, json)?;
        let mut script = OwnedFile::create(&self.names.script, script)?;
        // A rename replaces silently. Taking the name first makes sure that the only file it
        // can replace is this empty one.
        let mut mp4 = OwnedFile::create(&self.names.mp4, "")?;
        retry(|| fs::rename(&self.video.path, &mp4.path))
            .map_err(|source| output_error(&mp4.path, source))?;
        for file in [&mut self.video, &mut mp4, &mut json, &mut script] {
            file.owned = false;
        }
        Ok(self.names)
    }
}

/// A file created by this export, deleted on drop while it is still `owned`.
#[derive(Debug)]
struct OwnedFile {
    path: PathBuf,
    owned: bool,
}

impl OwnedFile {
    /// Creates an empty file, or returns `None` if the name is taken.
    fn reserve(path: PathBuf) -> Result<Option<Self>, ExportError> {
        match Self::create(&path, "") {
            Ok(file) => Ok(Some(file)),
            Err(ExportError::OutputExists(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn create(path: &Path, content: &str) -> Result<Self, ExportError> {
        // create_new is atomic, so two exports can never get the same file.
        let mut file =
            retry(|| File::create_new(path)).map_err(|source| output_error(path, source))?;
        let owned = Self {
            path: path.to_path_buf(),
            owned: true,
        };
        let written = file.write_all(content.as_bytes());
        // Closed before `owned` can be dropped: Windows cannot delete an open file.
        drop(file);
        written.map_err(|source| output_error(path, source))?;
        Ok(owned)
    }
}

impl Drop for OwnedFile {
    fn drop(&mut self) {
        if self.owned {
            // Nothing useful can be done here if the file cannot be deleted.
            let _ = retry(|| fs::remove_file(&self.path));
        }
    }
}

/// Repeats a failing file operation for up to a second. Virus scanners hold new files open for a
/// moment, and Windows denies access to the name of a file that is just being deleted.
pub(crate) fn retry<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    use io::ErrorKind::{AlreadyExists, NotFound};
    for _ in 0..20 {
        match operation() {
            Err(error) if !matches!(error.kind(), AlreadyExists | NotFound) => {
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
    operation()
}

fn output_error(path: &Path, source: io::Error) -> ExportError {
    let path = path.to_path_buf();
    if source.kind() == io::ErrorKind::AlreadyExists {
        ExportError::OutputExists(path)
    } else {
        ExportError::Output { path, source }
    }
}
