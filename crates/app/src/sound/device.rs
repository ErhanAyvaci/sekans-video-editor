//! Opens the speakers and finds new ones when they disappear, on a thread of its own: Windows may
//! take a while for both.

use std::{
    io,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cpal::{
    BufferSize, ErrorKind, OutputCallbackInfo, StreamConfig,
    traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _},
};
use sekans_audio::SAMPLE_RATE;

use super::engine::{self, Engine, Link, Voice};
use crate::threads::wait_for;

struct Pauses {
    /// Between two attempts to find speakers.
    retry: Duration,
    /// Windows needs a moment to settle on another device.
    settle: Duration,
    /// Without playing, until the speakers are released. An open sound output keeps Windows from
    /// going to sleep.
    idle: Duration,
}

const PAUSES: Pauses = Pauses {
    retry: Duration::from_secs(2),
    settle: Duration::from_millis(200),
    idle: Duration::from_secs(10),
};

pub enum Command {
    /// Whether something is about to be heard.
    Want(bool),
    /// The stream with this number stopped.
    Lost(u32),
    Stop,
}

pub enum Report<V: Voice> {
    Connected(Link<V>),
    /// The last connection is dead.
    Closed,
    /// There are no usable speakers. The search goes on.
    Missing,
}

/// Something that plays sound until it is dropped.
pub trait Speakers<V: Voice>: Send + 'static {
    type Stream;
    type Error;

    /// Plays 48 kHz stereo. `lost` is called when that is no longer possible.
    fn open(
        &mut self,
        engine: Engine<V>,
        lost: impl FnMut() + Send + 'static,
    ) -> Result<Self::Stream, Self::Error>;
}

/// The default sound output of Windows.
pub struct SystemSpeakers {
    /// Start of the clock that the interface uses too.
    pub epoch: Instant,
}

impl<V: Voice> Speakers<V> for SystemSpeakers {
    type Stream = cpal::Stream;
    type Error = cpal::Error;

    fn open(
        &mut self,
        mut engine: Engine<V>,
        mut lost: impl FnMut() + Send + 'static,
    ) -> Result<cpal::Stream, cpal::Error> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        // Windows converts this to the rate and the channels of the device.
        let config = StreamConfig {
            channels: 2,
            sample_rate: SAMPLE_RATE,
            buffer_size: BufferSize::Default,
        };
        let epoch = self.epoch;
        let stream = device.build_output_stream(
            config,
            move |out: &mut [f32], info: &OutputCallbackInfo| {
                let time = info.timestamp();
                let delay = time.playback.duration_since(time.callback);
                engine.fill(out, (epoch.elapsed() + delay).as_secs_f64());
            },
            move |error: cpal::Error| match error.kind() {
                // It plays on.
                ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
                _ => lost(),
            },
            None,
        )?;
        stream.play()?;
        Ok(stream)
    }
}

/// The interface's hold on the thread.
pub struct Device<V: Voice> {
    thread: Option<JoinHandle<()>>,
    commands: Sender<Command>,
    reports: Receiver<Report<V>>,
}

impl<V: Voice> Device<V> {
    /// `wake` is called after every report.
    pub fn start(speakers: impl Speakers<V>, wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        Self::start_with(speakers, PAUSES, wake)
    }

    fn start_with(
        speakers: impl Speakers<V>,
        pauses: Pauses,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (commands, incoming) = mpsc::channel();
        let (outgoing, reports) = mpsc::channel();
        let own = commands.clone();
        let thread = thread::Builder::new()
            .name("sound".to_owned())
            .spawn(move || {
                let report = |report| {
                    // Nobody listens any more when the application closes.
                    let _ = outgoing.send(report);
                    wake();
                };
                serve(speakers, &pauses, &own, &incoming, report);
            })?;
        Ok(Self {
            thread: Some(thread),
            commands,
            reports,
        })
    }

    /// Without a thread; the test plays its part.
    #[cfg(test)]
    pub fn fake() -> (Self, Sender<Report<V>>, Receiver<Command>) {
        let (commands, incoming) = mpsc::channel();
        let (outgoing, reports) = mpsc::channel();
        let device = Self {
            thread: None,
            commands,
            reports,
        };
        (device, outgoing, incoming)
    }

    pub fn want(&self, wanted: bool) {
        let _ = self.commands.send(Command::Want(wanted));
    }

    pub fn report(&self) -> Option<Report<V>> {
        self.reports.try_recv().ok()
    }
}

impl<V: Voice> Drop for Device<V> {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        wait_for(self.thread.take());
    }
}

fn serve<V: Voice>(
    mut speakers: impl Speakers<V>,
    pauses: &Pauses,
    commands: &Sender<Command>,
    incoming: &Receiver<Command>,
    report: impl Fn(Report<V>),
) {
    let mut stream = None;
    let mut number = 0;
    let mut is_wanted = false;
    let mut is_missing = false;
    loop {
        if is_wanted && stream.is_none() {
            number += 1;
            let (link, engine) = engine::connect();
            let commands = commands.clone();
            let lost = move || {
                let _ = commands.send(Command::Lost(number));
            };
            if let Ok(opened) = speakers.open(engine, lost) {
                stream = Some(opened);
                is_missing = false;
                report(Report::Connected(link));
            } else if !is_missing {
                is_missing = true;
                report(Report::Missing);
            }
        }
        let command = match (is_wanted, stream.is_some()) {
            (true, false) => incoming.recv_timeout(pauses.retry),
            (false, true) => incoming.recv_timeout(pauses.idle),
            _ => incoming.recv().map_err(RecvTimeoutError::from),
        };
        match command {
            Ok(Command::Want(wanted)) => is_wanted = wanted,
            Ok(Command::Lost(lost)) if lost == number && stream.is_some() => {
                stream = None;
                report(Report::Closed);
                thread::sleep(pauses.settle);
            }
            Ok(Command::Lost(_)) => {}
            Err(RecvTimeoutError::Timeout) => {
                if !is_wanted {
                    stream = None;
                    report(Report::Closed);
                }
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use sekans_audio::Player as Synth;

    use super::*;

    /// What the test and its pretended speakers share.
    #[derive(Default)]
    struct Room {
        is_plugged_in: bool,
        attempts: u32,
        open: u32,
        lost: Vec<Box<dyn FnMut() + Send>>,
    }

    #[derive(Clone, Default)]
    struct Pretended(Arc<Mutex<Room>>);

    struct Stream(
        Pretended,
        #[expect(dead_code, reason = "lives as long as it plays")] Engine<Synth>,
    );

    impl Drop for Stream {
        fn drop(&mut self) {
            self.0.0.lock().unwrap().open -= 1;
        }
    }

    impl Speakers<Synth> for Pretended {
        type Stream = Stream;
        type Error = ();

        fn open(
            &mut self,
            engine: Engine<Synth>,
            lost: impl FnMut() + Send + 'static,
        ) -> Result<Stream, ()> {
            let mut room = self.0.lock().unwrap();
            room.attempts += 1;
            if !room.is_plugged_in {
                return Err(());
            }
            room.open += 1;
            room.lost.push(Box::new(lost));
            Ok(Stream(self.clone(), engine))
        }
    }

    const QUICK: Pauses = Pauses {
        retry: Duration::from_millis(5),
        settle: Duration::from_millis(1),
        idle: Duration::from_millis(20),
    };

    fn start(is_plugged_in: bool) -> (Device<Synth>, Pretended) {
        let speakers = Pretended::default();
        speakers.0.lock().unwrap().is_plugged_in = is_plugged_in;
        let device = Device::start_with(speakers.clone(), QUICK, || {}).unwrap();
        (device, speakers)
    }

    fn next(device: &Device<Synth>) -> Report<Synth> {
        let patience = Duration::from_secs(20);
        device.reports.recv_timeout(patience).unwrap()
    }

    #[test]
    fn missing_speakers_are_found_when_they_appear() {
        let (device, speakers) = start(false);
        assert_eq!(
            speakers.0.lock().unwrap().attempts,
            0,
            "not before it is wanted"
        );
        device.want(true);
        assert!(matches!(next(&device), Report::Missing));
        while speakers.0.lock().unwrap().attempts < 5 {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(device.report().is_none(), "said only once");
        speakers.0.lock().unwrap().is_plugged_in = true;
        assert!(matches!(next(&device), Report::Connected(_)));
    }

    #[test]
    fn speakers_that_disappear_are_replaced() {
        let (device, speakers) = start(true);
        device.want(true);
        assert!(matches!(next(&device), Report::Connected(_)));
        let mut lost = speakers.0.lock().unwrap().lost.remove(0);
        lost();
        // Windows may complain more than once.
        lost();
        assert!(matches!(next(&device), Report::Closed));
        assert!(matches!(next(&device), Report::Connected(_)));
        thread::sleep(Duration::from_millis(20));
        assert!(
            device.report().is_none(),
            "the old stream does not end the new one"
        );
        assert_eq!(speakers.0.lock().unwrap().open, 1);

        speakers.0.lock().unwrap().is_plugged_in = false;
        let mut lost = speakers.0.lock().unwrap().lost.remove(0);
        lost();
        assert!(matches!(next(&device), Report::Closed));
        assert!(matches!(next(&device), Report::Missing));
    }

    #[test]
    fn unused_speakers_are_released() {
        let (device, speakers) = start(true);
        device.want(true);
        assert!(matches!(next(&device), Report::Connected(_)));
        device.want(false);
        assert!(matches!(next(&device), Report::Closed));
        assert_eq!(speakers.0.lock().unwrap().open, 0);
        device.want(true);
        assert!(matches!(next(&device), Report::Connected(_)));
        drop(device);
        while speakers.0.lock().unwrap().open > 0 {
            thread::sleep(Duration::from_millis(1));
        }
    }
}
