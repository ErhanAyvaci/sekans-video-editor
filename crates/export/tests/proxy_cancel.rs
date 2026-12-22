//! Cancels the making of preview copies. Alone in its process, because it counts all FFmpeg
//! processes that this process has started.

#[path = "support/clips.rs"]
mod clips;
#[path = "support/folder.rs"]
mod folder;
#[path = "support/game.rs"]
mod game;

use std::process::Command;
use std::time::{Duration, Instant};

use clips::{Timing, video};
use sekans_export::media::{Proxy, ProxySource, inspect};
use sekans_export::{CancelToken, ExportError};
use sekans_render::Gpu;

const X264: &str = "-c:v libx264 -preset veryfast -pix_fmt yuv420p -bf 3 -g 50";

/// FFmpeg processes that were started by this test process.
fn running_ffmpeg() -> usize {
    let query = format!(
        "@(Get-CimInstance Win32_Process -Filter \"Name='ffmpeg.exe' AND ParentProcessId={}\").Count",
        std::process::id()
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &query])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn a_cancelled_copy_leaves_nothing() {
    let Some(tools) = folder::tools() else { return };
    let folder = folder::folder("yarım");
    let cache = folder.join("ara");
    let path = folder.join("uzun.mp4");
    video(
        &path,
        700,
        Timing::Fps(60, 1),
        &format!("{X264} -vf scale=960:720"),
    );
    let media = inspect(&tools, &path, &CancelToken::new()).unwrap();
    let mut sources = vec![ProxySource::Media(&media)];
    let config = game::short_config();
    if Gpu::headless().is_ok() {
        sources.push(ProxySource::Simulation(&config));
    }
    for source in sources {
        let cancel = CancelToken::new();
        let token = cancel.clone();
        let mut stopped = None;
        let result = Proxy::create(&tools, source, &cache, &cancel, &mut |frame, _| {
            if frame == 40 {
                token.cancel();
                stopped.get_or_insert_with(Instant::now);
            }
        });
        assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
        assert!(stopped.unwrap().elapsed() < Duration::from_secs(2));
        assert_eq!(folder::files(&cache), Vec::<String>::new());
        if cfg!(windows) {
            assert_eq!(running_ffmpeg(), 0);
        }
    }
}
