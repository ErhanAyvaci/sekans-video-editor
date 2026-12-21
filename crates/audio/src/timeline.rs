use std::collections::VecDeque;

use crate::{Cue, Note, Sound, Source, samples, unit};

/// Notes closer together than this many seconds sound as one.
pub const MERGE_WINDOW: f64 = 0.010;

/// Everything that starts within one [`MERGE_WINDOW`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Moment {
    /// Second of the first cue. The whole moment is heard then.
    pub time: f64,
    /// The most important note, the stronger one among equals.
    note: Option<Note>,
    /// Sum of the squared strengths of all hits.
    energy: f32,
    pub milestone: Option<u32>,
    pub goal: bool,
    pub finale: bool,
    pub burst: bool,
}

impl Moment {
    fn new(time: f64) -> Self {
        Self {
            time,
            note: None,
            energy: 0.0,
            milestone: None,
            goal: false,
            finale: false,
            burst: false,
        }
    }

    fn add(&mut self, sound: Sound) {
        match sound {
            Sound::Note(note) => self.add_note(Note {
                velocity: unit(note.velocity),
                pan: if note.pan.is_finite() { note.pan } else { 0.0 },
                ..note
            }),
            Sound::Milestone { step } => self.milestone = self.milestone.max(Some(step)),
            Sound::Goal => self.goal = true,
            Sound::Finale => self.finale = true,
            Sound::Burst => self.burst = true,
        }
    }

    fn add_note(&mut self, note: Note) {
        // A new ball comes with the hit that caused it. It makes that hit more important, but
        // must not count as a second one.
        if note.source != Source::Spawn {
            self.energy += note.velocity.powi(2);
        }
        let better = |old: Note| (note.source, note.velocity) > (old.source, old.velocity);
        if self.note.is_none_or(better) {
            self.note = Some(note);
        }
    }

    /// The one note that stands for all, with a strength that grows with their energy.
    pub fn note(&self) -> Option<Note> {
        /// Balls that only touch each other stay in the background, however many they are.
        const LOUDEST_BALLS: f32 = 0.5;
        self.note.map(|note| {
            let limit = match note.source {
                Source::Ball => LOUDEST_BALLS,
                _ => 1.0,
            };
            Note {
                velocity: self.energy.sqrt().min(limit).max(note.velocity),
                ..note
            }
        })
    }
}

/// Cues that wait for their time, joined into moments.
///
/// A moment is complete only when its window has passed, so it is released one window late.
pub(crate) struct Timeline {
    moments: VecDeque<Moment>,
}

impl Timeline {
    /// At least ten seconds of the densest sound.
    const CAPACITY: usize = 1024;

    pub fn new() -> Self {
        Self {
            moments: VecDeque::with_capacity(Self::CAPACITY),
        }
    }

    /// Adds a cue. Cues must come in order of time; one that is late joins the last moment.
    ///
    /// Never allocates. If the timeline is full, the last moment takes the cue.
    pub fn push(&mut self, cue: Cue) {
        let full = self.moments.len() == Self::CAPACITY;
        match self.moments.back_mut() {
            Some(last) if full || cue.time - last.time < MERGE_WINDOW => last.add(cue.sound),
            _ => {
                let mut moment = Moment::new(cue.time);
                moment.add(cue.sound);
                self.moments.push_back(moment);
            }
        }
    }

    /// Takes the next moment whose window has passed at sample `now`.
    pub fn pop_due(&mut self, now: u64) -> Option<Moment> {
        let first = self.moments.front()?;
        if samples(first.time) + samples(MERGE_WINDOW) > now {
            return None;
        }
        self.moments.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(time: f64, step: u32, velocity: f32, source: Source) -> Cue {
        Cue {
            time,
            sound: Sound::Note(Note {
                step,
                velocity,
                pan: 0.0,
                source,
            }),
        }
    }

    fn moments(cues: impl IntoIterator<Item = Cue>) -> Vec<Moment> {
        let mut timeline = Timeline::new();
        cues.into_iter().for_each(|cue| timeline.push(cue));
        std::iter::from_fn(|| timeline.pop_due(u64::MAX)).collect()
    }

    #[test]
    fn hits_within_10_ms_become_one() {
        let merged = moments([
            cue(1.0, 3, 0.3, Source::Wall),
            cue(1.009, 7, 0.4, Source::Wall),
            cue(1.0101, 9, 0.5, Source::Wall),
            cue(2.0, 1, 1.0, Source::Wall),
        ]);
        assert_eq!(merged.len(), 3);
        let first = merged[0].note().unwrap();
        assert_eq!((merged[0].time, first.step), (1.0, 7));
        assert!((first.velocity - 0.5).abs() < 1e-6);
        assert_eq!(merged[1].note().unwrap().step, 9);
        assert_eq!(merged[2].time, 2.0);
    }

    #[test]
    fn a_long_chain_of_close_hits_is_not_swallowed() {
        // 4 ms apart: the window restarts with every moment, so each holds three hits.
        let hits = (0..99).map(|n| cue(f64::from(n) * 0.004, 0, 0.1, Source::Wall));
        assert_eq!(moments(hits).len(), 33);
    }

    #[test]
    fn a_new_ball_does_not_double_its_hit() {
        let hit = cue(1.0, 4, 0.7, Source::Wall);
        let spawn = cue(1.0, 4, 0.6, Source::Spawn);
        let merged = moments([hit, spawn, spawn, spawn]);
        assert_eq!(merged.len(), 1);
        let note = merged[0].note().unwrap();
        assert_eq!(note.source, Source::Spawn);
        assert!((note.velocity - 0.7).abs() < 1e-6);
    }

    #[test]
    fn merged_strength_is_limited() {
        let strongest = |source| moments([cue(0.0, 0, 0.5, source); 50])[0].note().unwrap();
        assert_eq!(strongest(Source::Wall).velocity, 1.0);
        assert_eq!(strongest(Source::Ball).velocity, 0.5);
    }

    #[test]
    fn a_full_timeline_still_takes_the_finale() {
        let mut timeline = Timeline::new();
        let memory = timeline.moments.capacity();
        for n in 0..5000 {
            timeline.push(cue(f64::from(n), 0, 0.5, Source::Wall));
        }
        timeline.push(Cue {
            time: 5000.0,
            sound: Sound::Finale,
        });
        assert_eq!(timeline.moments.capacity(), memory);
        assert!(timeline.moments.back().unwrap().finale);
    }
}
