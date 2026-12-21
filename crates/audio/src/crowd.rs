use crate::voice::Rng;
use crate::{Note, SAMPLE_RATE, Source};

/// Decides which notes are left out when there are too many.
///
/// Every note costs one credit, and credits return at a fixed rate. Weak notes need more credits
/// in reserve than strong ones, so they are the first to go. Short bursts pass completely.
///
/// The collisions of a dense stretch lie on the even grid of physics steps and merge windows,
/// which would be heard as a hum. So there, the notes are also scattered by a few milliseconds.
pub(crate) struct Crowd {
    credits: f32,
    /// Sample at which `credits` was right.
    updated: u64,
    random: Rng,
}

impl Crowd {
    /// Notes per second that are heard for any length of time.
    const NOTES_PER_SECOND: f32 = 40.0;
    const MOST_CREDITS: f32 = 8.0;
    /// Notes are scattered while there are fewer credits than this.
    const DENSE: f32 = 4.0;
    /// Longest delay in seconds. Less than one video frame, so nobody sees a difference.
    const SCATTER: f32 = 0.0125;

    pub fn new() -> Self {
        Self {
            credits: Self::MOST_CREDITS,
            updated: 0,
            random: Rng::new(0x5ECA_4155),
        }
    }

    /// Decides about a note at sample `now`: the samples by which it is delayed, or `None` if it
    /// is left out.
    pub fn admit(&mut self, note: &Note, now: u64) -> Option<u64> {
        let passed = now.saturating_sub(self.updated) as f32 / SAMPLE_RATE as f32;
        self.credits = (self.credits + passed * Self::NOTES_PER_SECOND).min(Self::MOST_CREDITS);
        self.updated = now;

        let importance = match note.source {
            Source::Spawn => 1.0,
            _ => note.velocity,
        };
        let jitter = 0.5 + 0.5 * self.random.next();
        if self.credits < 1.0 + 2.0 * (1.0 - importance) + jitter {
            return None;
        }
        let dense = self.credits < Self::DENSE;
        self.credits -= 1.0;
        let scatter = (0.5 + 0.5 * self.random.next()) * Self::SCATTER * SAMPLE_RATE as f32;
        Some(if dense { scatter as u64 } else { 0 })
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    const RATE: u64 = SAMPLE_RATE as u64;

    fn note(source: Source, velocity: f32) -> Note {
        Note {
            step: 0,
            velocity,
            pan: 0.0,
            source,
        }
    }

    #[test]
    fn a_normal_pace_is_left_alone() {
        let mut crowd = Crowd::new();
        let weak = note(Source::Ball, 0.1);
        assert!((0..300).all(|n| crowd.admit(&weak, n * RATE / 30) == Some(0)));
    }

    #[test]
    fn a_flood_is_thinned_without_an_even_beat() {
        let mut crowd = Crowd::new();
        let spawn = note(Source::Spawn, 1.0);
        let heard: Vec<u64> = (0..1000)
            .map(|n| n * RATE / 100)
            .filter_map(|now| {
                let delay = crowd.admit(&spawn, now)?;
                assert!(delay < RATE / 60, "later than one video frame");
                Some(now + delay)
            })
            .collect();
        assert!((400..=410).contains(&heard.len()), "{}", heard.len());
        // A beat is there when many notes have the same place in its period.
        let dense = &heard[20..];
        for milliseconds in 5..=50 {
            let period = (milliseconds * RATE / 1000) as f32;
            let turns = dense.iter().map(|&time| time as f32 / period * TAU);
            let (x, y) = turns.fold((0.0, 0.0), |(x, y), turn| (x + turn.cos(), y + turn.sin()));
            let beat = f32::hypot(x, y) / dense.len() as f32;
            assert!(beat < 0.35, "{beat} at {milliseconds} ms");
        }
    }

    #[test]
    fn important_notes_stay() {
        let mut crowd = Crowd::new();
        let mut heard = [0; 2];
        for n in 0..1000 {
            let kinds = [note(Source::Spawn, 0.6), note(Source::Ball, 0.4)];
            let kind = usize::from(n % 4 != 0);
            heard[kind] += u32::from(crowd.admit(&kinds[kind], n * RATE / 100).is_some());
        }
        // 25 new balls and 75 weak hits per second for ten seconds.
        assert!(heard[0] > 240, "{heard:?}");
        assert!(heard[1] < 170, "{heard:?}");
    }
}
