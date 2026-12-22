//! Hands a finished video over to Windows.

use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

use crate::trial;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Plays it with the program that the user chose for videos.
    Video,
    /// Shows its folder with the file selected.
    Folder,
}

/// Returns at once. `failed` gets a Turkish message if it does not work.
pub fn open(target: Target, video: PathBuf, failed: impl FnOnce(String) + Send + 'static) {
    // Reaching a sleeping disk takes seconds. Without the thread nothing happens, which the user
    // sees; there is no better way to say it when not even a thread can be started.
    let _ = thread::Builder::new()
        .name("open".to_owned())
        .spawn(move || {
            if let Err(message) = open_now(target, &video) {
                failed(message);
            }
        });
}

fn open_now(target: Target, video: &Path) -> Result<(), String> {
    let explain = |error: io::Error| format!("Açılamadı: {error}");
    let mut command = if video.is_file() {
        match target {
            Target::Video => explorer("", video),
            Target::Folder => explorer("/select,", video),
        }
    } else {
        let folder = video.parent().filter(|folder| folder.is_dir());
        match (target, folder) {
            (Target::Folder, Some(folder)) => explorer("", folder),
            _ => return Err("Video yerinde yok; taşınmış veya silinmiş olabilir.".to_owned()),
        }
    };
    if trial::is_in_background() {
        trial::note(&format!("not started: {command:?}"));
        return Ok(());
    }
    command.spawn().map(drop).map_err(explain)
}

/// Explorer reads its command line in its own way: a comma or an equals sign separates, except in
/// quotes, and only the path may be in quotes. The usual quoting leaves them out without a space.
fn explorer(option: &str, path: &Path) -> Command {
    let mut command = Command::new("explorer.exe");
    let argument = format!("{option}\"{}\"", path.display());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(argument);
    }
    #[cfg(not(windows))]
    command.arg(argument);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_always_in_quotes() {
        for name in [
            "düz",
            "virgül,klasör",
            "eşit=iki",
            "artı&ve",
            "boşluklu Şöğüçı klasör",
            "hepsi, bir=arada & %TEMP%",
        ] {
            let path = format!(r"C:\Videolar\{name}\video.mp4");
            for (option, line) in [
                ("", format!(r#""explorer.exe" "{path}""#)),
                ("/select,", format!(r#""explorer.exe" /select,"{path}""#)),
            ] {
                let command = explorer(option, Path::new(&path));
                assert_eq!(format!("{command:?}"), line);
            }
        }
    }

    #[test]
    fn a_video_that_is_gone_is_explained() {
        let gone = Path::new("Z:/yok/böyle bir/video.mp4");
        for target in [Target::Video, Target::Folder] {
            let message = open_now(target, gone).unwrap_err();
            assert!(message.contains("silinmiş"), "{message}");
        }
    }
}
