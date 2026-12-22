//! Runs an FFmpeg program under supervision, so that no call can wait forever.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{CancelToken, ExportError};

/// How often the watcher looks at the process.
const TICK: Duration = Duration::from_millis(20);
/// Longest time counted per look. A computer that was asleep must not look like a hang.
const MAX_COUNTED: Duration = Duration::from_millis(100);
/// How long a killed process and its pipes get to disappear.
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// What the program is fed and what it prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// No input; stdout is returned by [`Process::wait`].
    Query,
    /// Input through [`Process::write`]; stdout carries FFmpeg's `-progress` report.
    Stream,
    /// No input; the caller reads stdout through [`Process::take_output`].
    Read,
    /// Input through [`Process::write`] while another thread reads [`Process::take_output`].
    Filter,
}

/// A running program. Dropping it kills the program and waits until it is gone.
#[derive(Debug)]
pub(crate) struct Process {
    stdin: Option<ChildStdin>,
    output: Option<Output>,
    stdout: Receiver<Vec<u8>>,
    stderr: Receiver<Vec<u8>>,
    activity: Arc<Activity>,
    cancel: CancelToken,
    /// Owns the child. `None` once its end has been reported.
    watcher: Option<JoinHandle<Ended>>,
}

/// What the watcher needs to know to tell a hang from a program that waits for its input.
#[derive(Debug, Default)]
struct Activity {
    /// Set while the caller waits for the program. Only then can the program be late.
    waiting: AtomicBool,
    /// Changes whenever the program gets something done.
    progress: AtomicU64,
    /// Added to the time limit, in milliseconds.
    allowance: AtomicU64,
    /// Set on drop.
    abandoned: AtomicBool,
}

impl Activity {
    fn advance(&self) {
        self.progress.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Debug)]
enum Ended {
    Exited(ExitStatus),
    Killed,
    Stalled(Duration),
    Lost(io::Error),
}

impl Process {
    /// `limit` is how long the program may go without any progress while the caller waits.
    pub(crate) fn spawn(
        mut command: Command,
        mode: Mode,
        cancel: &CancelToken,
        limit: Duration,
    ) -> io::Result<Self> {
        let mut child = command
            .stdin(match mode {
                Mode::Query | Mode::Read => Stdio::null(),
                Mode::Stream | Mode::Filter => Stdio::piped(),
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let activity = Arc::new(Activity::default());
        activity
            .waiting
            .store(mode == Mode::Query, Ordering::Relaxed);

        // The program blocks once a pipe is full, so both are drained the whole time.
        let stdin = child.stdin.take();
        let stderr = drain(child.stderr.take(), read_tail);
        let mut output = None;
        let stdout = match mode {
            Mode::Query => drain(child.stdout.take(), read_all),
            Mode::Stream => {
                let activity = Arc::clone(&activity);
                drain(child.stdout.take(), move |pipe| {
                    follow_progress(pipe, || activity.advance());
                    Vec::new()
                })
            }
            Mode::Read | Mode::Filter => {
                output = child.stdout.take().map(|pipe| Output {
                    pipe,
                    activity: Arc::clone(&activity),
                    timed: mode == Mode::Read,
                });
                drain(None::<ChildStdout>, read_all)
            }
        };
        let watcher = {
            let (activity, cancel) = (Arc::clone(&activity), cancel.clone());
            thread::spawn(move || watch(child, &activity, &cancel, limit))
        };
        Ok(Self {
            stdin,
            output,
            stdout,
            stderr,
            activity,
            cancel: cancel.clone(),
            watcher: Some(watcher),
        })
    }

    /// The stdout of [`Mode::Read`] and [`Mode::Filter`]. It ends when the program has ended for
    /// any reason; [`wait`](Self::wait) tells which.
    ///
    /// # Panics
    ///
    /// In the other modes and when called twice.
    pub(crate) fn take_output(&mut self) -> Output {
        self.output.take().expect("stdout is read elsewhere")
    }

    /// Sends input. After `false` the program no longer reads and [`wait`](Self::wait) says why.
    pub(crate) fn write(&mut self, data: &[u8]) -> bool {
        // Small enough that a slow program still shows progress within a frame.
        const CHUNK: usize = 256 * 1024;
        let Some(stdin) = &mut self.stdin else {
            return false;
        };
        self.activity.waiting.store(true, Ordering::Relaxed);
        for chunk in data.chunks(CHUNK) {
            if stdin.write_all(chunk).is_err() {
                return false;
            }
            self.activity.advance();
        }
        self.activity.waiting.store(false, Ordering::Relaxed);
        true
    }

    /// Ends the input, waits for the program and returns its stdout. The time limit grows by
    /// `allowance`.
    pub(crate) fn wait(&mut self, allowance: Duration) -> Result<Vec<u8>, ExportError> {
        let allowance = u64::try_from(allowance.as_millis()).unwrap_or(u64::MAX);
        self.activity.allowance.store(allowance, Ordering::Relaxed);
        self.activity.advance();
        self.activity.waiting.store(true, Ordering::Relaxed);
        drop(self.stdin.take());

        let ended = self.watcher.take().map(JoinHandle::join);
        if self.cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        match ended {
            Some(Ok(Ended::Exited(status))) if status.success() => Ok(received(&self.stdout)),
            Some(Ok(Ended::Stalled(waited))) => Err(ExportError::Stalled {
                waited,
                stderr: stderr_tail(&received(&self.stderr)),
            }),
            Some(Ok(Ended::Lost(error))) => Err(ExportError::ffmpeg(error.to_string())),
            _ => Err(ExportError::ffmpeg(stderr_tail(&received(&self.stderr)))),
        }
    }
}

/// Stdout of a running program.
#[derive(Debug)]
pub(crate) struct Output {
    pipe: ChildStdout,
    activity: Arc<Activity>,
    /// Whether waiting for output counts towards the time limit. Not while the program may in
    /// turn be waiting for its input.
    timed: bool,
}

impl Read for Output {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.timed {
            self.activity.waiting.store(true, Ordering::Relaxed);
        }
        let read = self.pipe.read(buffer);
        if matches!(read, Ok(1..)) {
            self.activity.advance();
        }
        if self.timed {
            self.activity.waiting.store(false, Ordering::Relaxed);
        }
        read
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // Killed before stdin closes, otherwise FFmpeg would start finalising the file.
        self.activity.abandoned.store(true, Ordering::Relaxed);
        if let Some(watcher) = self.watcher.take() {
            watcher.thread().unpark();
            let _ = watcher.join();
        }
    }
}

/// Waits for the end of the child and kills it if it is cancelled, abandoned or stuck.
fn watch(mut child: Child, activity: &Activity, cancel: &CancelToken, limit: Duration) -> Ended {
    let mut idle = Duration::ZERO;
    let mut seen = 0;
    let mut last_look = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ended::Exited(status),
            Ok(None) => {}
            Err(error) => {
                kill(&mut child);
                return Ended::Lost(error);
            }
        }
        if cancel.is_cancelled() || activity.abandoned.load(Ordering::Relaxed) {
            kill(&mut child);
            return Ended::Killed;
        }
        let allowance = Duration::from_millis(activity.allowance.load(Ordering::Relaxed));
        if idle >= limit.saturating_add(allowance) {
            kill(&mut child);
            return Ended::Stalled(idle);
        }

        thread::park_timeout(TICK);
        let now = Instant::now();
        let passed = (now - last_look).min(MAX_COUNTED);
        last_look = now;
        let progress = activity.progress.load(Ordering::Relaxed);
        if progress != seen || !activity.waiting.load(Ordering::Relaxed) {
            seen = progress;
            idle = Duration::ZERO;
        } else {
            idle += passed;
        }
    }
}

/// Kills the child and waits until it is gone, because Windows cannot delete its open file.
fn kill(child: &mut Child) {
    let _ = child.kill();
    let started = Instant::now();
    // Not `wait`: a process stuck inside a driver may never end.
    while matches!(child.try_wait(), Ok(None)) && started.elapsed() < EXIT_WAIT {
        thread::sleep(Duration::from_millis(5));
    }
}

/// Reads a pipe on its own thread, so that a pipe that never closes cannot block the caller.
fn drain<R: Read + Send + 'static>(
    pipe: Option<R>,
    read: impl FnOnce(R) -> Vec<u8> + Send + 'static,
) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    if let Some(pipe) = pipe {
        thread::spawn(move || sender.send(read(pipe)));
    }
    receiver
}

fn received(pipe: &Receiver<Vec<u8>>) -> Vec<u8> {
    pipe.recv_timeout(EXIT_WAIT).unwrap_or_default()
}

fn read_all(mut pipe: impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    // What was read before an error is still returned.
    let _ = pipe.read_to_end(&mut bytes);
    bytes
}

/// Reads to the end but keeps only recent output, so a long export cannot fill memory.
fn read_tail(pipe: impl Read) -> Vec<u8> {
    const LIMIT: usize = 64 * 1024;
    let mut reader = BufReader::new(pipe);
    let mut kept = Vec::new();
    while let Ok(chunk) = reader.fill_buf() {
        if chunk.is_empty() {
            break;
        }
        kept.extend_from_slice(chunk);
        let read = chunk.len();
        reader.consume(read);
        if kept.len() > 2 * LIMIT {
            kept.drain(..kept.len() - LIMIT);
        }
    }
    kept
}

/// Calls `advanced` when a `-progress` report shows more frames or bytes than the one before.
/// The reports themselves prove nothing: a stuck encoder may still print them.
fn follow_progress(pipe: impl Read, mut advanced: impl FnMut()) {
    let mut last = [Vec::new(), Vec::new()];
    for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
        for (key, last) in [b"frame=".as_slice(), b"total_size="].iter().zip(&mut last) {
            if line.starts_with(key) && *last != line {
                last.clone_from(&line);
                advanced();
            }
        }
    }
}

/// Keeps the last lines of FFmpeg's stderr, which is where the cause of a failure is.
fn stderr_tail(bytes: &[u8]) -> String {
    const MAX_LINES: usize = 12;
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(MAX_LINES)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_is_drained_but_bounded() {
        let mut noise = vec![b'x'; 1_000_000];
        noise.extend_from_slice(b"\nson hata");
        let kept = read_tail(noise.as_slice());
        assert!(kept.len() <= 128 * 1024);
        assert!(kept.ends_with(b"son hata"));
    }

    #[test]
    fn repeated_reports_are_not_progress() {
        let count = |text: &str| {
            let mut count = 0;
            follow_progress(text.as_bytes(), || count += 1);
            count
        };
        let stuck = "frame=7\r\nfps=3.1\r\ntotal_size=48\r\nspeed=1x\r\nprogress=continue\r\n";
        assert_eq!(count(stuck), 2);
        assert_eq!(count(&stuck.repeat(5)), 2);
        assert_eq!(count(&format!("{stuck}frame=8\r\ntotal_size=48\r\n")), 3);
    }
}
