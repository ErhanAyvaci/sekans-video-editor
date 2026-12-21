use std::f32::consts::TAU;

use sekans_sim::{Arena, EventKind, TimedEvent};

use crate::scale::MAX_STEP;
use crate::unit;

/// Something to be heard at a certain second of the video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cue {
    /// Seconds of video time.
    pub time: f64,
    pub sound: Sound,
}

/// What is heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sound {
    /// A single struck note.
    Note(Note),
    /// Three quick rising notes from this step of the scale.
    Milestone { step: u32 },
    /// Silent itself: the [`Finale`](Self::Finale) and the [`Burst`](Self::Burst) sound like a
    /// success instead of like the end of the time.
    Goal,
    /// The ending. Fades out by itself together with the video.
    Finale,
    /// The balls fly apart.
    Burst,
}

/// A single struck note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    /// Step of the pentatonic scale, see [`pentatonic_hz`](crate::pentatonic_hz).
    pub step: u32,
    /// Strength, 0.0..=1.0.
    pub velocity: f32,
    /// -1.0 is left, 1.0 is right.
    pub pan: f32,
    pub source: Source,
}

/// Cause of a note, least important first. When it gets crowded, important notes stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Ball,
    Blade,
    Wall,
    Spawn,
}

impl Cue {
    /// The sound of an event. `None` for hits too weak to be heard and for unknown events.
    pub fn from_event(timed: &TimedEvent) -> Option<Self> {
        /// Softer hits, such as balls that lie on each other, are silent.
        const WEAKEST: f32 = 0.05;
        let event = &timed.event;
        // The impact speed grows much faster than the loudness people hear.
        let strength = unit(event.intensity).sqrt();
        let (source, velocity) = match event.kind {
            EventKind::Spawn => (Source::Spawn, 0.55 + 0.45 * strength),
            EventKind::WallHit => (Source::Wall, strength),
            EventKind::BladeHit => (Source::Blade, 0.7 * strength),
            EventKind::BallHit => (Source::Ball, 0.5 * strength),
            kind => {
                let sound = match kind {
                    EventKind::Milestone(_) => Sound::Milestone {
                        step: base_step(event.count),
                    },
                    EventKind::Goal => Sound::Goal,
                    EventKind::Finale => Sound::Finale,
                    EventKind::Burst => Sound::Burst,
                    _ => return None,
                };
                return Some(Self {
                    time: timed.video_time,
                    sound,
                });
            }
        };
        (velocity >= WEAKEST).then(|| Self {
            time: timed.video_time,
            sound: Sound::Note(Note {
                step: base_step(event.count) + place_step(event.position),
                velocity,
                pan: pan(event.position),
                source,
            }),
        })
    }
}

/// Steps that the place of a hit can add to the height given by the count.
const PLACE_STEPS: u32 = 4;

/// Rises by about one step with every doubling and stays at the limit from 1000 on.
fn base_step(count: u32) -> u32 {
    const HIGHEST: u32 = MAX_STEP - PLACE_STEPS;
    let progress = f64::from(count.max(1)).log10() / 3.0;
    ((progress * f64::from(HIGHEST)) as u32).min(HIGHEST)
}

/// Every place around the arena has its own note, and neighbors differ. Without this, all notes
/// of a crowded moment would be the same.
fn place_step([x, y]: [f32; 2]) -> u32 {
    const PATTERN: [u32; 5] = [0, 3, 1, PLACE_STEPS, 2];
    const SECTORS: f32 = 25.0;
    let [center_x, center_y] = Arena::STANDARD.center;
    let turn = (y - center_y).atan2(x - center_x) / TAU + 0.5;
    PATTERN[(turn * SECTORS) as usize % PATTERN.len()]
}

fn pan([x, _]: [f32; 2]) -> f32 {
    let arena = Arena::STANDARD;
    let pan = (x - arena.center[0]) / arena.radius;
    if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use sekans_sim::SimEvent;

    use super::*;

    fn timed(kind: EventKind, intensity: f32, count: u32, position: [f32; 2]) -> TimedEvent {
        TimedEvent {
            video_time: 2.5,
            event: SimEvent {
                tick: 1,
                kind,
                position,
                intensity,
                count,
            },
        }
    }

    fn note(kind: EventKind, intensity: f32, count: u32, position: [f32; 2]) -> Note {
        let cue = Cue::from_event(&timed(kind, intensity, count, position)).unwrap();
        assert_eq!(cue.time, 2.5);
        match cue.sound {
            Sound::Note(note) => note,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn notes_rise_with_the_count_and_stay_at_the_limit() {
        for angle in 0..36 {
            let (sin, cos) = (TAU * angle as f32 / 36.0).sin_cos();
            let place = [540.0 + 400.0 * cos, 800.0 + 400.0 * sin];
            let step = |count| note(EventKind::WallHit, 1.0, count, place).step;
            assert!((1..5000).all(|count| step(count) <= step(count + 1)));
            assert_eq!(step(1000), step(1) + MAX_STEP - PLACE_STEPS);
            assert_eq!(step(u32::MAX), step(1000));
            assert!(step(1000) <= MAX_STEP);
            assert_eq!(step(0), step(1));
        }
    }

    #[test]
    fn strength_and_side_come_from_the_event() {
        let left = note(EventKind::WallHit, 0.25, 1, [140.0, 800.0]);
        let right = note(EventKind::WallHit, 1.0, 1, [940.0, 800.0]);
        assert_eq!((left.velocity, left.pan), (0.5, -1.0));
        assert_eq!((right.velocity, right.pan), (1.0, 1.0));
        let kinds = [EventKind::BallHit, EventKind::BladeHit, EventKind::WallHit];
        let loudness = kinds.map(|kind| note(kind, 0.5, 1, [540.0, 800.0]).velocity);
        assert!(loudness.is_sorted());
    }

    #[test]
    fn broken_numbers_never_leave_this_function() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let spawn = note(EventKind::Spawn, bad, 1, [bad, bad]);
            assert!((0.0..=1.0).contains(&spawn.velocity));
            assert_eq!(spawn.pan, 0.0);
            assert!(spawn.step <= MAX_STEP);
            let hit = timed(EventKind::WallHit, bad, 1, [540.0, 800.0]);
            assert_eq!(Cue::from_event(&hit), None);
        }
    }
}
