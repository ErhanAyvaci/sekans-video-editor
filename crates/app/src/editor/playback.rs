//! Where the playhead is, and the clock that moves it.

use sekans_sim::FRAMES_PER_SECOND;

use crate::preview::clock::Clock;

#[derive(Default)]
pub struct Playback {
    /// From 0 up to and including the length of the video.
    frame: u64,
    /// Only while it plays.
    clock: Option<Clock>,
    /// Grows whenever the playhead does not simply go on.
    jumps: u64,
}

impl Playback {
    /// Position of the playhead. At the end of the video it is behind the last frame.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn is_playing(&self) -> bool {
        self.clock.is_some()
    }

    /// Plays or pauses. At the end it starts over.
    pub fn toggle(&mut self, duration: u64) {
        if self.is_playing() {
            self.pause();
        } else if duration > 0 {
            if self.frame >= duration {
                self.frame = 0;
            }
            self.clock = Some(Clock::new());
            self.jumps += 1;
        }
    }

    pub fn pause(&mut self) {
        self.clock = None;
    }

    /// Goes on playing from there if it plays.
    pub fn seek(&mut self, frame: u64) {
        self.jumps += u64::from(self.frame != frame);
        self.frame = frame;
    }

    /// Changes with every start and every jump.
    pub fn jumps(&self) -> u64 {
        self.jumps
    }

    /// The very second of the video that is seen now.
    pub fn time(&self) -> f64 {
        let rest = self.clock.as_ref().map_or(0.0, Clock::rest);
        self.frame as f64 / f64::from(FRAMES_PER_SECOND) + rest
    }

    /// Corrects the clock while it plays, so that the picture stays with the sound.
    pub fn shift(&mut self, seconds: f64) {
        if let Some(clock) = &mut self.clock {
            clock.shift(seconds);
        }
    }

    /// `now` is any clock in seconds.
    pub fn update(&mut self, now: f64, duration: u64) {
        if let Some(clock) = &mut self.clock {
            self.frame += u64::from(clock.tick(now));
            if self.frame >= duration {
                self.clock = None;
            }
        }
        self.frame = self.frame.min(duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_plays_60_frames_a_second_and_stops_at_the_end() {
        let mut playback = Playback::default();
        playback.toggle(0);
        assert!(!playback.is_playing(), "nothing to play");
        playback.toggle(150);
        for index in 0..=60 {
            playback.update(7.0 + f64::from(index) / 60.0, 150);
        }
        assert!(playback.frame().abs_diff(60) <= 1);
        for index in 60..=180 {
            playback.update(7.0 + f64::from(index) / 60.0, 150);
        }
        assert_eq!((playback.frame(), playback.is_playing()), (150, false));
        playback.toggle(150);
        assert_eq!((playback.frame(), playback.is_playing()), (0, true));
    }

    #[test]
    fn it_never_stays_behind_the_end() {
        let mut playback = Playback::default();
        playback.seek(500);
        playback.update(0.0, 120);
        assert_eq!(playback.frame(), 120);
    }
}
