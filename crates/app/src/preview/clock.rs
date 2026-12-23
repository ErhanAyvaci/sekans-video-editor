//! Turns real time into frames of the video.

use sekans_sim::FRAMES_PER_SECOND;

/// Longest pause between two drawings, in seconds, that is made up for. After a longer one, such
/// as moving the window or sleep, the preview continues from where it was.
const MAX_CATCH_UP: f64 = 0.1;
/// Longest pause, in seconds, that counts as slowness rather than as an interruption.
const MAX_SLOW: f64 = 0.25;
/// Seconds over which the speed is judged.
const WINDOW: f64 = 1.5;

pub struct Clock {
    last: Option<f64>,
    /// Frames of the video that are due, with the fraction of the next one.
    owed: f64,
    /// Time judged so far, in seconds, and the frames missed in it.
    watched: f64,
    missed: f64,
    is_behind: bool,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            last: None,
            // Halfway, so that small deviations of a 60 Hz screen never add or drop a frame.
            owed: 0.5,
            watched: 0.0,
            missed: 0.0,
            is_behind: false,
        }
    }

    /// Number of frames to move on. `now` is any clock in seconds.
    pub fn tick(&mut self, now: f64) -> u32 {
        let passed = (now - self.last.replace(now).unwrap_or(now)).max(0.0);
        let frames = f64::from(FRAMES_PER_SECOND);
        self.judge();
        self.watched += passed.min(MAX_SLOW);
        self.missed += (passed.min(MAX_SLOW) - passed.min(MAX_CATCH_UP)) * frames;
        self.owed += passed.min(MAX_CATCH_UP) * frames;
        let due = self.owed.floor().max(0.0);
        self.owed -= due;
        due as u32
    }

    /// Frames of the last tick that the simulation has not computed yet. They come later, the
    /// video just runs slower.
    pub fn miss(&mut self, frames: u32) {
        self.missed += f64::from(frames);
    }

    /// Moves the video by so many seconds. Backwards it stands still until they are over.
    pub fn shift(&mut self, seconds: f64) {
        self.owed += seconds * f64::from(FRAMES_PER_SECOND);
    }

    /// Seconds of video from the frame of this moment to this very moment.
    pub fn rest(&self) -> f64 {
        (self.owed - 0.5) / f64::from(FRAMES_PER_SECOND)
    }

    /// Whether the preview is clearly slower than the video will be.
    pub fn is_behind(&self) -> bool {
        self.is_behind
    }

    fn judge(&mut self) {
        if self.watched >= WINDOW {
            let share = self.missed / (self.watched * f64::from(FRAMES_PER_SECOND));
            // Two limits, so that the note does not flicker.
            self.is_behind = share > if self.is_behind { 0.03 } else { 0.12 };
            (self.watched, self.missed) = (0.0, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames after drawing `count` times, `interval` seconds apart.
    fn frames(clock: &mut Clock, start: f64, interval: f64, count: u32) -> Vec<u32> {
        (0..=count)
            .map(|index| clock.tick(start + f64::from(index) * interval))
            .collect()
    }

    #[test]
    fn the_video_runs_at_its_speed_on_every_screen() {
        for hz in [24.0, 30.0, 50.0, 60.0, 75.0, 144.0, 240.0] {
            let due = frames(&mut Clock::new(), 5.0, 1.0 / hz, (hz * 10.0) as u32);
            let total: u32 = due.iter().sum();
            assert!(total.abs_diff(600) <= 1, "{hz} Hz: {total}");
        }
    }

    #[test]
    fn a_60_hz_screen_shows_every_frame_once() {
        let mut clock = Clock::new();
        clock.tick(0.0);
        for index in 1..600 {
            let jitter = if index % 2 == 0 { 0.004 } else { -0.004 };
            assert_eq!(clock.tick(f64::from(index) / 60.0 + jitter), 1, "{index}");
        }
    }

    #[test]
    fn long_interruptions_are_not_made_up_for() {
        let mut clock = Clock::new();
        clock.tick(0.0);
        assert!(clock.tick(3600.0) <= 7);
        assert_eq!(clock.tick(3600.0 + 1.0 / 60.0), 1);
        // A clock that jumps back must not hurt either.
        assert_eq!(clock.tick(10.0), 0);
        assert!(!clock.is_behind());
    }

    #[test]
    fn slowness_is_noticed_and_forgotten() {
        let mut clock = Clock::new();
        let mut now = 0.0;
        let mut play = |clock: &mut Clock, seconds: f64, missing: u32| {
            for index in 0..(seconds * 60.0) as u32 {
                now += 1.0 / 60.0;
                clock.tick(now);
                if index % 3 == 0 {
                    clock.miss(missing);
                }
            }
            clock.is_behind()
        };
        assert!(!play(&mut clock, 4.0, 0));
        assert!(play(&mut clock, 4.0, 1));
        assert!(!play(&mut clock, 4.0, 0));
        // Drawing five times per second is slow too, without any fault of the simulation.
        frames(&mut clock, 100.0, 0.2, 20);
        assert!(clock.is_behind());
    }

    #[test]
    fn one_interruption_is_no_slowness() {
        let mut clock = Clock::new();
        frames(&mut clock, 0.0, 1.0 / 60.0, 30);
        frames(&mut clock, 20.0, 1.0 / 60.0, 200);
        assert!(!clock.is_behind());
    }
}
