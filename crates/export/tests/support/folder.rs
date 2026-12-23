//! Folders and tools for tests with the real FFmpeg.

use std::fs;
use std::io::Write;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use sekans_export::{ExportError, FfmpegTools};

/// Written past the test harness, which hides the output of passing tests.
pub fn skip(reason: &str) {
    let _ = writeln!(std::io::stderr(), "ATLANDI: {reason}");
}

pub fn tools() -> Option<FfmpegTools> {
    match FfmpegTools::from_path() {
        Ok(tools) => Some(tools),
        Err(ExportError::ToolNotFound(_)) => {
            skip("FFmpeg bulunamadı, bu test FFmpeg gerektirir");
            None
        }
        Err(other) => panic!("{other}"),
    }
}

/// A folder used by one test of one process, deleted at the end even if the test panics.
pub struct TestFolder(PathBuf);

impl Deref for TestFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            let message = format!("{} silinemedi: {error}", self.0.display());
            // A second panic would abort and hide the first one.
            if std::thread::panicking() {
                let _ = writeln!(std::io::stderr(), "{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

/// Creates an empty folder whose name has spaces and Turkish letters.
pub fn folder(test: &str) -> TestFolder {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("Çıktı ğüşıöç İ {test} {}-{id}", std::process::id());
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir(&path).unwrap();
    TestFolder(path)
}

#[allow(dead_code, reason = "not every test uses it")]
pub fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
