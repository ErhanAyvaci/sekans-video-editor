//! Switches for trying out the application without disturbing the person at the computer. They
//! are environment variables that nobody sees in the interface; without them nothing changes.

use std::{env, ffi::OsStr, io::Write, path::PathBuf};

/// Set to `1`, the preview starts with its sound turned off and never opens the speakers. Videos
/// keep their sound.
const SILENT: &str = "SEKANS_SESSIZ";
/// Set to `1`, the window stays outside of the screen, never comes to the front, and opens no
/// other program. Includes [`SILENT`].
const BACKGROUND: &str = "SEKANS_ARKA_PLAN";
/// Takes the place of the user's video folder.
const VIDEO_FOLDER: &str = "SEKANS_TEST_VIDEO_FOLDER";

pub fn is_silent() -> bool {
    is_on(env::var_os(SILENT).as_deref()) || is_in_background()
}

pub fn is_in_background() -> bool {
    is_on(env::var_os(BACKGROUND).as_deref())
}

pub fn video_folder() -> Option<PathBuf> {
    env::var_os(VIDEO_FOLDER)
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

/// Writes down what would have been shown to the user.
pub fn note(text: &str) {
    // `eprintln!` would panic when stderr is closed.
    let _ = writeln!(std::io::stderr(), "{BACKGROUND}: {text}");
}

fn is_on(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_only_on_when_it_is_asked_for() {
        assert!(is_on(Some(OsStr::new("1"))));
        for value in [None, Some(""), Some("0")] {
            assert!(!is_on(value.map(OsStr::new)), "{value:?}");
        }
    }
}
