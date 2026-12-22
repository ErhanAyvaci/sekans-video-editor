//! Scenarios shared by the tests and the examples.
#![allow(dead_code, reason = "every test uses only some of these")]

use sekans_audio::{Cue, Frame, MAX_STEP, Note, SAMPLE_RATE, Score, Sound, Source, mix};
use sekans_config::{SoundConfig, Timbre};
use sekans_sim::{
    EventKind, FINALE_BURST_AT, FINALE_DURATION, FRAMES_PER_SECOND, GameMode, RunStatus, SimEvent,
    Simulation, Snapshot, Speed, StepRate, TimedEvent,
};

pub fn sound(timbre: Timbre) -> SoundConfig {
    SoundConfig {
        timbre,
        ..SoundConfig::default()
    }
}

pub fn play(timbre: Timbre, score: &Score) -> Vec<Frame> {
    mix(&sound(timbre), score).unwrap()
}

pub fn hit(time: f64, step: u32, velocity: f32, pan: f32) -> Cue {
    let note = Note {
        step,
        velocity,
        pan,
        source: Source::Wall,
    };
    Cue {
        time,
        sound: Sound::Note(note),
    }
}

/// The chord for a reached goal.
pub fn finale(time: f64) -> [Cue; 2] {
    [Sound::Goal, Sound::Finale].map(|sound| Cue { time, sound })
}

/// Repeatable random numbers in 0.0..1.0.
pub fn random_numbers(mut state: u64) -> impl FnMut() -> f64 {
    move || {
        // Numerical Recipes LCG; the high bits are random enough here.
        state = state.wrapping_mul(6_364_136_223_846_793_005);
        state = state.wrapping_add(1_442_695_040_888_963_407);
        (state >> 40) as f64 / (1u64 << 24) as f64
    }
}

/// Twelve seconds of a typical round: few collisions at first, dozens per second at the end.
///
/// The user approved the timbres with this score, so it stays as it is.
pub fn demo_score() -> Score {
    const FINALE: f64 = 9.6;
    const FIRST_RATE: f64 = 1.3;
    const LAST_RATE: f64 = 45.0;
    let mut random = random_numbers(20_261_221);

    let mut cues = Vec::new();
    let mut time = 0.4;
    while time < FINALE - 0.15 {
        let progress = time / FINALE;
        let base = progress * f64::from(MAX_STEP - 4);
        let velocity = 0.35 + 0.65 * random().powi(2);
        let step = (base + random() * 5.0) as u32;
        let pan = random() * 2.0 - 1.0;
        cues.push(hit(time, step, velocity as f32, pan as f32));
        let rate = FIRST_RATE * (LAST_RATE / FIRST_RATE).powf(progress);
        time += (0.4 + 1.2 * random()) / rate;
    }
    cues.extend(finale(FINALE));
    Score {
        cues,
        duration: 12.5,
    }
}

/// Stand-in for the real game: makes up the events of a round without any physics.
///
/// The balls multiply from 1 to `goal`, and the collisions grow with them.
pub struct Rehearsal {
    rate: StepRate,
    goal: u32,
    time_limit: f64,
    random: Box<dyn FnMut() -> f64 + Send>,
    tick: u64,
    count: u32,
    finale: Option<u64>,
    finale_frames: u32,
    burst: bool,
}

impl Rehearsal {
    pub fn new(rate: StepRate, goal: u32, time_limit: f64) -> Self {
        Self {
            rate,
            goal,
            time_limit,
            random: Box::new(random_numbers(7)),
            tick: 0,
            count: 1,
            finale: None,
            finale_frames: 0,
            burst: false,
        }
    }

    /// Plays to the end. Returns the events and the length of the video.
    pub fn run(self) -> (Vec<TimedEvent>, f64) {
        let mut simulation = Simulation::new(Box::new(self));
        let mut events = Vec::new();
        while !simulation.is_finished() {
            simulation.advance_frame(&mut events);
        }
        (events, simulation.video_time())
    }

    fn elapsed(&self) -> f32 {
        self.finale_frames as f32 / FRAMES_PER_SECOND as f32
    }

    /// How often something happens in this step that happens `rate` times per second.
    fn times(&mut self, rate: f64) -> u32 {
        (rate * f64::from(self.rate.dt()) + (self.random)()) as u32
    }

    fn event(&mut self, kind: EventKind, distance: f64, strength: f64) -> SimEvent {
        let (sin, cos) = ((self.random)() * std::f64::consts::TAU).sin_cos();
        let position = [540.0 + distance * cos, 800.0 + distance * sin].map(|x| x as f32);
        SimEvent {
            tick: self.tick,
            kind,
            position,
            intensity: (strength * (0.2 + 0.8 * (self.random)())) as f32,
            count: self.count,
        }
    }
}

impl GameMode for Rehearsal {
    fn step_rate(&self) -> StepRate {
        self.rate
    }

    fn begin_frame(&mut self) -> Speed {
        if self.finale.is_none() {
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
        if self.elapsed() > FINALE_BURST_AT {
            if !self.burst {
                self.burst = true;
                let burst = self.event(EventKind::Burst, 0.0, 1.0);
                events.push(burst);
            }
            return;
        }

        let balls = f64::from(self.count);
        for _ in 0..self.times(balls * 1.5) {
            let hit = self.event(EventKind::BladeHit, 200.0, 0.8);
            events.push(hit);
        }
        for _ in 0..self.times((balls * balls / 40.0).min(balls * 3.0)) {
            let hit = self.event(EventKind::BallHit, 300.0, 0.5);
            events.push(hit);
        }
        for _ in 0..self.times(balls * 0.36 + 0.8) {
            let hit = self.event(EventKind::WallHit, 400.0, 1.0);
            events.push(hit);
            if self.finale.is_some() || self.count == self.goal {
                continue;
            }
            self.count += 1;
            events.push(SimEvent {
                kind: EventKind::Spawn,
                count: self.count,
                ..hit
            });
            if [10, 50, 100, 250, 500, 1000].contains(&self.count) {
                events.push(SimEvent {
                    kind: EventKind::Milestone(self.count),
                    count: self.count,
                    ..hit
                });
            }
        }

        let reached = self.count == self.goal;
        let late = self.tick as f64 * f64::from(self.rate.dt()) >= self.time_limit;
        if self.finale.is_none() && (reached || late) {
            self.finale = Some(self.tick);
            if reached {
                let goal = self.event(EventKind::Goal, 0.0, 1.0);
                events.push(goal);
            }
            let finale = self.event(EventKind::Finale, 0.0, 1.0);
            events.push(finale);
        }
    }

    fn snapshot(&self, _: &mut Snapshot) {}

    fn status(&self) -> RunStatus {
        match self.finale {
            None => RunStatus::Running,
            Some(_) if self.elapsed() >= FINALE_DURATION => RunStatus::Finished,
            Some(tick) => RunStatus::Finale { tick },
        }
    }
}

/// Far more than any game will ever send: 2000 strong collisions per second for 45 seconds while
/// the count rises to 1000, then the whole ending.
pub fn flood() -> Score {
    const END: f64 = 45.0;
    const RATE: f64 = 2000.0;
    let mut random = random_numbers(99);
    let event = |video_time, kind, position, count| TimedEvent {
        video_time,
        event: SimEvent {
            tick: 0,
            kind,
            position,
            intensity: 1.0,
            count,
        },
    };
    let mut events = Vec::new();
    for n in 0..(END * RATE) as u32 {
        let time = f64::from(n) / RATE;
        let count = (1000.0_f64).powf(time / END) as u32;
        let kinds = [
            EventKind::WallHit,
            EventKind::Spawn,
            EventKind::BladeHit,
            EventKind::BallHit,
        ];
        let position = [140.0 + 800.0 * random(), 400.0 + 800.0 * random()].map(|x| x as f32);
        events.push(event(time, kinds[n as usize % 4], position, count));
        if n % 9000 == 0 {
            events.push(event(time, EventKind::Milestone(count), position, count));
        }
    }
    let middle = [540.0, 800.0];
    for (time, kind) in [
        (END, EventKind::Goal),
        (END, EventKind::Finale),
        (END + f64::from(FINALE_BURST_AT), EventKind::Burst),
    ] {
        events.push(event(time, kind, middle, 1000));
    }
    Score::from_events(&events, END + f64::from(FINALE_DURATION))
}

pub fn rms(sound: &[Frame]) -> f64 {
    let squares = sound.as_flattened().iter().map(|&s| f64::from(s).powi(2));
    (squares.sum::<f64>() / (sound.len() * 2) as f64).sqrt()
}

pub fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-12).log10()
}

/// Part of a sound between two seconds.
pub fn part(sound: &[Frame], from: f64, to: f64) -> &[Frame] {
    let index = |seconds: f64| (seconds * f64::from(SAMPLE_RATE)) as usize;
    &sound[index(from)..index(to)]
}

/// Largest value above 14 kHz. The notes hardly reach that high, but any jump does.
pub fn click_level(sound: &[Frame]) -> f64 {
    const TAPS: i32 = 64;
    const CUTOFF: f64 = 14_000.0 / SAMPLE_RATE as f64;
    let filter: Vec<f64> = (-TAPS..=TAPS)
        .map(|n| {
            let x = f64::from(n);
            let low = if n == 0 {
                2.0 * CUTOFF
            } else {
                (std::f64::consts::TAU * CUTOFF * x).sin() / (x * std::f64::consts::TAU / 2.0)
            };
            let window = 0.5 + 0.5 * (x * std::f64::consts::TAU / 2.0 / f64::from(TAPS + 1)).cos();
            (f64::from(u8::from(n == 0)) - low) * window
        })
        .collect();
    let left: Vec<f64> = sound.iter().map(|frame| frame[0].into()).collect();
    left.windows(filter.len())
        .map(|part| {
            part.iter()
                .zip(&filter)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                .abs()
        })
        .fold(0.0, f64::max)
}
