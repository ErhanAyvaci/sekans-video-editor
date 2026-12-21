use crate::{SimEvent, Snapshot, Speed, StepRate};

/// Rules and physics of one game.
///
/// Only [`Simulation`](crate::Simulation) drives a mode: for each video frame it calls
/// [`begin_frame`](Self::begin_frame) once and then [`step`](Self::step) as often as the returned
/// speed requires. Everyone else uses the simulation.
pub trait GameMode: Send {
    /// Physics steps per simulated second. Never changes during a run.
    fn step_rate(&self) -> StepRate;

    /// Starts the next video frame and tells how fast time passes in it. Durations in video time,
    /// such as those of the finale, are counted here.
    fn begin_frame(&mut self) -> Speed;

    /// Advances the physics by one step and appends what happened to `events`.
    fn step(&mut self, events: &mut Vec<SimEvent>);

    /// Overwrites every field of `out`, reusing the memory of its lists.
    fn snapshot(&self, out: &mut Snapshot);

    /// How far the run has come.
    fn status(&self) -> RunStatus;
}

/// How far a run has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    /// The game is being played.
    Running,
    /// The finale has started.
    Finale {
        /// The physics step that started it.
        tick: u64,
    },
    /// The video is over.
    Finished,
}
