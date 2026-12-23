//! Ending threads before the application closes.

use std::{
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How long the closing application waits for FFmpeg to stop and for the unfinished files to be
/// deleted. It takes a moment; only a stuck driver needs longer.
const LONGEST_GOODBYE: Duration = Duration::from_secs(5);

/// Waits for threads that were told to end, but not forever.
pub fn wait_for(threads: impl IntoIterator<Item = JoinHandle<()>>) {
    let end = Instant::now() + LONGEST_GOODBYE;
    for thread in threads {
        while !thread.is_finished() && Instant::now() < end {
            thread::sleep(Duration::from_millis(1));
        }
        if thread.is_finished() {
            // Also waits until Windows has told the graphics driver about the end of the thread.
            // That must not happen while the closing window gives up its own graphics device.
            let _ = thread.join();
        }
    }
}
