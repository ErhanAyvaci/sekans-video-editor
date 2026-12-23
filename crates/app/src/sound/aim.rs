//! Keeps the notes on the picture, although screen and sound card have their own clocks and a busy
//! computer shows the video slower than it is.

/// Deviation in seconds that is corrected at once.
const JUMP: f64 = 0.06;
/// Lasting deviation in seconds that is corrected.
const DRIFT: f64 = 0.01;
/// The same when the picture follows the sound: a third of a frame.
const PICTURE_DRIFT: f64 = 0.005;
/// Weight of one more measurement in the lasting deviation.
const WEIGHT: f64 = 0.1;
/// Seconds over which the speed of the video is measured.
const SPAN: f64 = 0.25;
/// Longer pauses between two pictures are interruptions and tell nothing about the speed.
const INTERRUPTION: f64 = 0.25;
/// Less slowness than this is only noise.
const LEAST_STRETCH: f64 = 0.05;

/// Finds the place on the clock of the synthesizer for every second of the video.
pub struct Aim {
    /// The last picture: its second of the video, and the distance from there to the clock of the
    /// synthesizer.
    last: Option<(f64, f64)>,
    deviation: f64,
    drift: f64,
    speed: Speed,
}

impl Aim {
    pub fn new() -> Self {
        Self {
            last: None,
            deviation: 0.0,
            drift: DRIFT,
            speed: Speed::default(),
        }
    }

    /// For finished sound, which sets the pace: the video is moved by [`lead`](Self::lead).
    pub fn for_picture() -> Self {
        Self {
            drift: PICTURE_DRIFT,
            ..Self::new()
        }
    }

    /// By how many seconds the sound was ahead of the picture at the last measurement, if both
    /// have the same second 0. Whoever takes it moves the video by as much.
    pub fn lead(&mut self) -> f64 {
        let Some((time, distance)) = &mut self.last else {
            return 0.0;
        };
        *time += *distance;
        std::mem::take(distance)
    }

    /// Takes in that second `time` of the video is seen at `now`, while second 0 of the
    /// synthesizer was heard at `zero`. Single measurements are a few milliseconds off, so the
    /// distance only follows when that lasts; otherwise the rhythm would shake.
    pub fn measure(&mut self, now: f64, time: f64, zero: f64) {
        self.speed.measure(now, time);
        let measured = now - time - zero;
        let Some(expected) = self.distance(time) else {
            self.last = Some((time, measured));
            return;
        };
        let deviation = measured - expected;
        let mut correction = 0.0;
        if deviation.abs() > JUMP {
            correction = deviation;
        } else {
            self.deviation += (deviation - self.deviation) * WEIGHT;
            if self.deviation.abs() > self.drift {
                correction = self.deviation;
            }
        }
        if correction != 0.0 {
            self.deviation = 0.0;
        }
        self.last = Some((time, expected + correction));
    }

    /// Second of the synthesizer that is heard when this second of the video is seen. A slow
    /// video takes longer to get there.
    pub fn place(&self, time: f64) -> Option<f64> {
        self.distance(time).map(|distance| time + distance)
    }

    fn distance(&self, time: f64) -> Option<f64> {
        let (last, distance) = self.last?;
        Some(distance + (time - last) * self.speed.stretch())
    }
}

/// How much slower than normal the video runs.
#[derive(Default)]
struct Speed {
    /// Real and video second at which the current span began.
    start: Option<(f64, f64)>,
    last: f64,
    /// Real seconds that one second of the video took longer, in the last two spans.
    stretches: [f64; 2],
}

impl Speed {
    fn measure(&mut self, now: f64, time: f64) {
        let is_interrupted = now - self.last > INTERRUPTION;
        self.last = now;
        let Some((start, start_time)) = self.start.filter(|_| !is_interrupted) else {
            self.start = Some((now, time));
            return;
        };
        let (passed, shown) = (now - start, time - start_time);
        if passed < SPAN {
            return;
        }
        self.start = Some((now, time));
        // A video that stands still has no speed that could be used.
        if shown > passed * 0.1 {
            self.stretches = [self.stretches[1], passed / shown - 1.0];
        }
    }

    /// Only what both spans show, so that a single hiccup is not taken for slowness.
    fn stretch(&self) -> f64 {
        let stretch = self.stretches[0].min(self.stretches[1]);
        if stretch < LEAST_STRETCH {
            0.0
        } else {
            stretch
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: f64 = 1.0 / 60.0;

    #[test]
    fn shaking_measurements_do_not_move_the_notes() {
        let mut aim = Aim::new();
        for n in 0..1000 {
            let time = f64::from(n) * PICTURE;
            aim.measure(time + 3.0 + f64::from(n % 5 - 2) * 0.004, time, 0.0);
            assert!((aim.place(9.0).unwrap() - 11.992).abs() < 1e-9);
        }
    }

    #[test]
    fn drift_and_interruptions_are_followed() {
        let mut aim = Aim::new();
        let mut time = 0.0;
        for n in 0..5000 {
            time = f64::from(n) * PICTURE;
            // Far more than two real clocks differ.
            let real = f64::from(n) * 0.0005;
            aim.measure(time, time, -real);
            assert!((aim.place(time).unwrap() - time - real).abs() < 0.02, "{n}");
        }
        aim.measure(time + 100.0, time, 0.0);
        assert!((aim.place(time + 0.1).unwrap() - time - 100.1).abs() < 1e-9);
    }

    #[test]
    fn a_slow_video_gets_its_notes_later() {
        for speed in [0.3, 0.6, 0.9] {
            let mut aim = Aim::new();
            for n in 0..600 {
                let now = f64::from(n) * PICTURE;
                let time = now * speed;
                aim.measure(now, time, 0.0);
                if now > 1.0 {
                    let error = aim.place(time + 0.13).unwrap() - (time + 0.13) / speed;
                    assert!(error.abs() < 0.015, "{speed}, {now}: {error}");
                }
            }
        }
    }

    #[test]
    fn one_hiccup_is_no_slowness() {
        let mut aim = Aim::new();
        let mut lost = 0.0;
        for n in 0..600 {
            if n == 300 {
                lost = 0.1;
            }
            let time = f64::from(n) * PICTURE;
            aim.measure(time + lost, time, 0.0);
            let ahead = aim.place(time + 0.13).unwrap();
            assert!((ahead - time - 0.13 - lost).abs() < 1e-9, "{n}");
        }
    }
}
