use sekans_config::SoundConfig;
use sekans_sim::{FINALE_DURATION, TimedEvent};

use crate::crowd::Crowd;
use crate::limiter;
use crate::synth::Synth;
use crate::timeline::{MERGE_WINDOW, Moment, Timeline};
use crate::{Cue, Frame, SAMPLE_RATE, samples, unit};

/// Turns events into sound, one sample at a time.
///
/// Its clock starts at second 0 of the video and moves on with every [`next_frame`]. Push the
/// events of a stretch of video before the clock gets there; what comes later is still heard, but
/// late. After [`new`](Self::new), nothing in here allocates memory, so both [`push`] and
/// [`next_frame`] may be called on the audio thread.
///
/// [`next_frame`]: Self::next_frame
/// [`push`]: Self::push
pub struct Player {
    timeline: Timeline,
    crowd: Crowd,
    synth: Synth,
    /// Samples produced so far.
    clock: u64,
    /// Sample at which everything has faded out.
    end: Option<u64>,
    goal: bool,
    finale: bool,
    volume: f32,
    target_volume: f32,
}

impl Player {
    /// Delay of the output in samples (15 ms): it takes a moment to know which hits belong
    /// together, and the limiter looks ahead.
    pub const LATENCY: usize = (MERGE_WINDOW * SAMPLE_RATE as f64) as usize + limiter::LATENCY;

    pub fn new(config: &SoundConfig) -> Self {
        let volume = unit(config.volume);
        Self {
            timeline: Timeline::new(),
            crowd: Crowd::new(),
            synth: Synth::new(config.timbre),
            clock: 0,
            end: None,
            goal: false,
            finale: false,
            volume,
            target_volume: volume,
        }
    }

    /// Changes timbre and volume while playing. Notes that already sound keep their timbre.
    pub fn set_sound(&mut self, config: &SoundConfig) {
        self.synth.set_timbre(config.timbre);
        self.target_volume = unit(config.volume);
    }

    /// Adds an event of the simulation. Events must come in order.
    pub fn push(&mut self, event: &TimedEvent) {
        if let Some(cue) = Cue::from_event(event) {
            self.push_cue(cue);
        }
    }

    /// Adds a cue. Cues must come in order of time. A time that cannot be right (NaN, or more
    /// than a minute ahead) means now, so that not even then an ending is lost.
    pub fn push_cue(&mut self, cue: Cue) {
        const FARTHEST: f64 = 60.0;
        let now = self.position();
        let time = if (0.0..now + FARTHEST).contains(&cue.time) {
            cue.time
        } else {
            now
        };
        self.timeline.push(Cue { time, ..cue });
    }

    /// Fades out so that everything is silent at this second of the video. The finale does this by
    /// itself; the earlier end counts.
    pub fn end_at(&mut self, seconds: f64) {
        let end = samples(seconds).saturating_add(samples(MERGE_WINDOW));
        self.end = Some(self.end.map_or(end, |old| old.min(end)));
    }

    /// Second of the video up to which events have been used. The sound itself is
    /// [`LATENCY`](Self::LATENCY) samples behind.
    pub fn position(&self) -> f64 {
        self.clock as f64 / f64::from(SAMPLE_RATE)
    }

    /// Number of notes that sound right now, at most [`MAX_VOICES`](crate::MAX_VOICES).
    pub fn active_voices(&self) -> usize {
        self.synth.active_voices()
    }

    /// Computes the next stereo sample.
    pub fn next_frame(&mut self) -> Frame {
        const FADE_SECONDS: f64 = 0.4;
        while let Some(moment) = self.timeline.pop_due(self.clock) {
            self.play(&moment);
        }
        if let Some(end) = self.end {
            let left = end.saturating_sub(self.clock);
            if left <= samples(FADE_SECONDS) {
                self.synth.fade_out(left);
            }
        }
        self.clock += 1;

        // Moves to a new volume within a few hundredths of a second, without a step.
        let missing = self.target_volume - self.volume;
        self.volume = if missing.abs() < 1e-4 {
            self.target_volume
        } else {
            self.volume + missing / 480.0
        };
        self.synth.next_frame().map(|sample| sample * self.volume)
    }

    fn play(&mut self, moment: &Moment) {
        /// Hits must not cover the ending.
        const HIT_GAIN_IN_FINALE: f32 = 0.4;
        self.goal |= moment.goal;
        // The first of these stands for the whole moment.
        if moment.finale && !self.finale {
            self.finale = true;
            self.synth.finale(self.goal);
            self.end_at(moment.time + f64::from(FINALE_DURATION));
        } else if moment.burst {
            self.synth.burst(self.goal);
        } else if let Some(step) = moment.milestone {
            self.synth.milestone(step);
        } else if let Some(note) = moment.note()
            && let Some(delay) = self.crowd.admit(&note, self.clock)
        {
            let gain = if self.finale { HIT_GAIN_IN_FINALE } else { 1.0 };
            self.synth
                .strike(note.step, note.velocity, note.pan, gain, delay);
        }
    }
}
