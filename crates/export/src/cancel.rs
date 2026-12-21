use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Cancels an export from another thread. Clones share the same state.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the running export. Calls that wait for FFmpeg return within a moment.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}
