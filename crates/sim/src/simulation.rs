use sekans_config::{FieldError, GameConfig, ProjectConfig};

use crate::multiplier::BallMultiplier;
use crate::{FRAMES_PER_SECOND, GameMode, RunStatus, SimEvent, Snapshot, TimedEvent};

/// Plays a game one video frame at a time.
///
/// This is the only place that relates physics steps to video time. Frame `n` is on screen from
/// second `n / 60` and shows the state before its own steps, so frame 0 is the starting position:
///
/// ```text
/// while !simulation.is_finished() {
///     simulation.snapshot(&mut snapshot);   // draw it, or skip this when only sound is needed
///     simulation.advance_frame(&mut events);
/// }
/// ```
///
/// The loop runs once per frame of the video.
pub struct Simulation {
    mode: Box<dyn GameMode>,
    frame: u64,
    /// Kept only for its memory.
    step_events: Vec<SimEvent>,
}

impl Simulation {
    /// Starts the game that the config describes, or returns everything that is wrong with it.
    ///
    /// The same config gives exactly the same run.
    pub fn from_config(config: &ProjectConfig) -> Result<Self, Vec<FieldError>> {
        config.validate()?;
        let GameConfig::BallMultiplier(game) = &config.mode;
        Ok(Self::new(Box::new(BallMultiplier::new(game, config.seed))))
    }

    /// Starts a run at frame 0.
    pub fn new(mode: Box<dyn GameMode>) -> Self {
        Self {
            mode,
            frame: 0,
            step_events: Vec::with_capacity(256),
        }
    }

    /// Runs the physics of the current frame, appends its events in order of time and moves on to
    /// the next frame. Does nothing once the run is finished.
    ///
    /// The events lie after [`video_time`](Self::video_time) before the call and not after
    /// `video_time` after it.
    pub fn advance_frame(&mut self, events: &mut Vec<TimedEvent>) {
        if self.is_finished() {
            return;
        }
        let speed = self.mode.begin_frame();
        let steps = u64::from(self.mode.step_rate().steps_per_frame(speed));
        let steps_per_second = (steps * u64::from(FRAMES_PER_SECOND)) as f64;
        for step in 1..=steps {
            self.mode.step(&mut self.step_events);
            let video_time = (self.frame * steps + step) as f64 / steps_per_second;
            events.extend(
                self.step_events
                    .drain(..)
                    .map(|event| TimedEvent { video_time, event }),
            );
        }
        self.frame += 1;
    }

    /// Writes the state of the current frame into `out`. Reuse `out` to avoid allocations.
    pub fn snapshot(&self, out: &mut Snapshot) {
        self.mode.snapshot(out);
    }

    /// Number of the current frame. When finished, the number of frames in the video.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Second of the video at which the current frame appears. When finished, the length of the
    /// video.
    pub fn video_time(&self) -> f64 {
        self.frame as f64 / f64::from(FRAMES_PER_SECOND)
    }

    /// How far the run has come.
    pub fn status(&self) -> RunStatus {
        self.mode.status()
    }

    /// Whether the video is over.
    pub fn is_finished(&self) -> bool {
        self.status() == RunStatus::Finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EventKind, FINALE_BURST_AT, FINALE_DURATION, Finale, Outcome, Speed, StepRate};

    /// Reports every step as an event and reaches its goal at a fixed step.
    struct Script {
        rate: StepRate,
        goal_tick: u64,
        tick: u64,
        finale_frames: u32,
    }

    impl Script {
        fn elapsed(&self) -> f32 {
            self.finale_frames as f32 / FRAMES_PER_SECOND as f32
        }
    }

    impl GameMode for Script {
        fn step_rate(&self) -> StepRate {
            self.rate
        }

        fn begin_frame(&mut self) -> Speed {
            if self.tick < self.goal_tick {
                return Speed::Normal;
            }
            let slow = self.elapsed() < FINALE_BURST_AT;
            self.finale_frames += 1;
            if slow {
                Speed::SlowMotion
            } else {
                Speed::Normal
            }
        }

        fn step(&mut self, events: &mut Vec<SimEvent>) {
            self.tick += 1;
            events.push(SimEvent {
                tick: self.tick,
                kind: if self.tick == self.goal_tick {
                    EventKind::Finale
                } else {
                    EventKind::WallHit
                },
                position: [0.0; 2],
                intensity: 1.0,
                count: 1,
            });
        }

        fn snapshot(&self, out: &mut Snapshot) {
            out.tick = self.tick;
            out.finale = (self.tick >= self.goal_tick).then(|| Finale {
                outcome: Outcome::GoalReached,
                bursts: true,
                count: 1,
                elapsed: self.elapsed(),
            });
        }

        fn status(&self) -> RunStatus {
            if self.tick < self.goal_tick {
                RunStatus::Running
            } else if self.elapsed() < FINALE_DURATION {
                RunStatus::Finale {
                    tick: self.goal_tick,
                }
            } else {
                RunStatus::Finished
            }
        }
    }

    /// Reaches the goal in the middle of frame 1.
    fn script(rate: StepRate) -> (Simulation, u64) {
        let goal_tick = u64::from(rate.hz() / FRAMES_PER_SECOND) * 3 / 2;
        let mode = Script {
            rate,
            goal_tick,
            tick: 0,
            finale_frames: 0,
        };
        (Simulation::new(Box::new(mode)), goal_tick)
    }

    #[test]
    fn slow_motion_lasts_the_same_video_time_at_every_rate() {
        for rate in StepRate::ALL {
            let (mut simulation, _) = script(rate);
            let mut events = Vec::new();
            let mut snapshot = Snapshot::default();
            let mut ticks = Vec::new();
            let mut elapsed = Vec::new();
            while !simulation.is_finished() {
                simulation.snapshot(&mut snapshot);
                ticks.push(snapshot.tick);
                elapsed.extend(snapshot.finale.map(|finale| finale.elapsed));
                simulation.advance_frame(&mut events);
            }

            // Frames 0 and 1 are normal, the finale fills the rest.
            assert_eq!(simulation.frame(), 2 + 180);
            assert_eq!(simulation.video_time(), 182.0 / 60.0);
            assert_eq!(ticks.len(), 182);
            assert_eq!(elapsed.len(), 180);
            assert_eq!((elapsed[0], elapsed[60]), (0.0, FINALE_BURST_AT));

            let normal = u64::from(rate.hz() / FRAMES_PER_SECOND);
            for (frame, pair) in ticks.windows(2).enumerate() {
                let slow = (2..62).contains(&frame);
                let expected = if slow { normal / 4 } else { normal };
                assert_eq!(pair[1] - pair[0], expected, "{rate:?}, frame {frame}");
            }
        }
    }

    #[test]
    fn events_carry_the_video_time_of_their_step() {
        for rate in StepRate::ALL {
            let (mut simulation, goal_tick) = script(rate);
            let mut events = Vec::new();
            while !simulation.is_finished() {
                let start = simulation.video_time();
                let known = events.len();
                simulation.advance_frame(&mut events);
                let new = &events[known..];
                assert!(new.first().unwrap().video_time > start);
                assert_eq!(new.last().unwrap().video_time, simulation.video_time());
                assert!(new.is_sorted_by(|a, b| a.video_time < b.video_time));
            }

            let finale = events
                .iter()
                .find(|timed| timed.event.kind == EventKind::Finale)
                .unwrap();
            assert_eq!(finale.event.tick, goal_tick);
            assert_eq!(finale.video_time, 1.5 / 60.0);
        }
    }

    #[test]
    fn a_finished_run_stays_as_it_is() {
        let (mut simulation, _) = script(StepRate::Hz240);
        let mut events = Vec::new();
        while !simulation.is_finished() {
            simulation.advance_frame(&mut events);
        }
        let (frames, known) = (simulation.frame(), events.len());
        simulation.advance_frame(&mut events);
        assert_eq!((simulation.frame(), events.len()), (frames, known));
    }
}
