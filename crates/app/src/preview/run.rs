//! Plays the simulation on a thread of its own, a few frames ahead of the screen.

use std::{
    io,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
};

use sekans_config::ProjectConfig;
use sekans_sim::{Simulation, Snapshot, TimedEvent};

/// Frames that wait to be taken. Evens out single slow frames.
const LEAD: usize = 6;

/// One frame of the video.
pub struct Frame {
    pub snapshot: Snapshot,
    /// What happened since the frame before.
    pub events: Vec<TimedEvent>,
    /// Second of the video at which the frame appears.
    pub video_time: f64,
    /// Whether the video ends with this frame.
    pub is_last: bool,
}

pub enum Next {
    Frame(Box<Frame>),
    /// The simulation is still computing it.
    NotYet,
    /// The thread stopped without a last frame, or that one is already taken.
    Nothing,
}

/// Dropping it stops the thread.
pub struct Run {
    frames: Receiver<Box<Frame>>,
}

impl Run {
    /// `ready` is called once, when the first frame is there.
    pub fn start(config: ProjectConfig, ready: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let (sender, frames) = mpsc::sync_channel(LEAD);
        thread::Builder::new()
            .name("preview".to_owned())
            .spawn(move || play(&config, &sender, ready))?;
        Ok(Self { frames })
    }

    /// Returns at once.
    pub fn next(&self) -> Next {
        match self.frames.try_recv() {
            Ok(frame) => Next::Frame(frame),
            Err(TryRecvError::Empty) => Next::NotYet,
            Err(TryRecvError::Disconnected) => Next::Nothing,
        }
    }
}

fn play(config: &ProjectConfig, frames: &SyncSender<Box<Frame>>, ready: impl FnOnce()) {
    let mut ready = Some(ready);
    let mut events = Vec::new();
    // Only valid settings are played, so an error cannot come here.
    let Ok(mut simulation) = Simulation::from_config(config) else {
        return;
    };
    while !simulation.is_finished() {
        let mut snapshot = Snapshot::default();
        simulation.snapshot(&mut snapshot);
        let past = std::mem::take(&mut events);
        let video_time = simulation.video_time();
        simulation.advance_frame(&mut events);
        let frame = Frame {
            snapshot,
            events: past,
            video_time,
            is_last: simulation.is_finished(),
        };
        if frames.send(Box::new(frame)).is_err() {
            return; // Nobody watches any more.
        }
        if let Some(ready) = ready.take() {
            ready();
        }
    }
}
