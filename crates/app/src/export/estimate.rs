//! How long the export will still take, and the ones after it.

use std::collections::VecDeque;

/// Seconds over which the speed is measured.
const WINDOW: f64 = 6.0;
/// Seconds between two measurements.
const PAUSE: f64 = 0.25;
/// Seconds of steady work before the first estimate. The first frames are much slower.
const SETTLING: f64 = 2.0;
/// Seconds that completing the file takes after the last frame.
const FINISHING: f64 = 1.0;
/// How many finished videos tell how long the next ones take.
const REMEMBERED: usize = 10;

pub struct Estimate {
    /// Seconds and finished frames.
    measured: VecDeque<(f64, u64)>,
    began: Option<f64>,
    /// Seconds that are shown.
    shown: Option<u32>,
}

impl Estimate {
    pub fn new() -> Self {
        Self {
            measured: VecDeque::new(),
            began: None,
            shown: None,
        }
    }

    /// `now` is any clock in seconds.
    pub fn observe(&mut self, now: f64, frame: u64, total: u64) {
        if frame == 0 {
            return;
        }
        let began = *self.began.get_or_insert(now);
        if let Some((last, _)) = self.measured.back()
            && now - last < PAUSE
        {
            return;
        }
        self.measured.push_back((now, frame));
        while self
            .measured
            .get(1)
            .is_some_and(|(time, _)| now - time >= WINDOW)
        {
            self.measured.pop_front();
        }
        let (first_time, first_frame) = self.measured[0];
        let (time, frames) = (now - first_time, frame.saturating_sub(first_frame));
        if now - began < SETTLING || frames == 0 {
            return;
        }
        let rest = total.saturating_sub(frame) as f64 * time / frames as f64 + FINISHING;
        let rest = rounded(rest);
        // It may count down freely, but small doubts do not make it count up again.
        if self
            .shown
            .is_none_or(|shown| rest < shown || rest > shown + 2 * step(shown))
        {
            self.shown = Some(rest);
        }
    }

    /// `None` while nobody knows.
    pub fn seconds(&self) -> Option<f64> {
        self.shown.map(f64::from)
    }

    pub fn text(&self) -> String {
        match self.shown {
            None => "Kalan süre hesaplanıyor".to_owned(),
            Some(0..=5) => "Birkaç saniye kaldı".to_owned(),
            Some(seconds @ 6..=90) => format!("Yaklaşık {seconds} saniye kaldı"),
            Some(seconds) => format!("Yaklaşık {} dakika kaldı", seconds.div_ceil(60)),
        }
    }
}

/// What finished videos tell about those that wait.
#[derive(Default)]
pub struct Speeds(VecDeque<Sample>);

struct Sample {
    /// Seconds.
    work: f64,
    video: f64,
    is_game: bool,
}

impl Speeds {
    /// `work` and `video` are the seconds that it took and that the video has.
    pub fn learn(&mut self, work: f64, video: f64, is_game: bool) {
        self.0.push_back(Sample {
            work,
            video,
            is_game,
        });
        if self.0.len() > REMEMBERED {
            self.0.pop_front();
        }
    }

    /// Seconds that a video probably takes. How long a game lasts turns out while it is played, so
    /// only other games tell something about it.
    pub fn expect(&self, length: Option<f64>) -> Option<f64> {
        let sum = |part: fn(&Sample) -> f64, games_only: bool| -> f64 {
            let samples = self.0.iter();
            let samples = samples.filter(|sample| sample.is_game || !games_only);
            samples.map(part).sum()
        };
        let (work, parts) = match length {
            Some(length) => (
                sum(|sample| sample.work, false) * length,
                sum(|sample| sample.video, false),
            ),
            None => (sum(|sample| sample.work, true), sum(|_| 1.0, true)),
        };
        (parts > 0.0).then(|| work / parts)
    }
}

/// Everything that is left. `None` while nobody knows.
pub fn total_text(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds else {
        return "Toplam kalan süre hesaplanıyor".to_owned();
    };
    let seconds = rounded(seconds.max(1.0));
    let time = match (seconds, seconds.div_ceil(60)) {
        (..=90, _) => format!("{seconds} saniye"),
        (_, minutes @ ..60) => format!("{minutes} dakika"),
        (_, minutes) => {
            let minutes = minutes.next_multiple_of(5);
            match (minutes / 60, minutes % 60) {
                (hours, 0) => format!("{hours} saat"),
                (hours, minutes) => format!("{hours} saat {minutes} dakika"),
            }
        }
    };
    format!("Toplam yaklaşık {time} kaldı")
}

/// Seconds between two numbers that are shown.
fn step(seconds: u32) -> u32 {
    if seconds > 90 { 60 } else { 5 }
}

fn rounded(seconds: f64) -> u32 {
    let seconds = seconds.ceil() as u32;
    seconds.next_multiple_of(step(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The texts while `total` frames are made at this many per second.
    fn texts(total: u64, speed: impl Fn(f64) -> f64) -> Vec<(f64, String)> {
        let mut estimate = Estimate::new();
        let (mut now, mut done) = (100.0, 0.0);
        let mut texts: Vec<(f64, String)> = Vec::new();
        while done < total as f64 {
            estimate.observe(now, done as u64, total);
            let text = estimate.text();
            if texts.last().is_none_or(|(_, last)| *last != text) {
                texts.push((now - 100.0, text));
            }
            now += 0.1;
            done += 0.1 * speed(now - 100.0);
        }
        texts
    }

    #[test]
    fn it_waits_for_a_steady_speed_and_then_counts_down() {
        // The speed trembles by a fifth.
        let texts = texts(2400, |time| 100.0 * (1.0 + 0.2 * (time * 7.0).sin()));
        assert_eq!(texts[0].1, "Kalan süre hesaplanıyor");
        let (first, text) = &texts[1];
        assert!((2.0..3.0).contains(first), "{first}");
        assert_eq!(text, "Yaklaşık 25 saniye kaldı");
        assert_eq!(texts.last().unwrap().1, "Birkaç saniye kaldı");
        assert_eq!(texts.len(), 6, "{texts:?}");
    }

    #[test]
    fn it_follows_when_the_computer_gets_slower() {
        let texts = texts(3000, |time| if time < 10.0 { 100.0 } else { 20.0 });
        let numbers = |text: &str| text.contains("dakika");
        assert!(!numbers(&texts[1].1));
        assert!(texts.iter().any(|(_, text)| numbers(text)), "{texts:?}");
    }

    #[test]
    fn minutes_are_shown_for_long_videos() {
        let texts = texts(30_000, |_| 100.0);
        assert_eq!(texts[1].1, "Yaklaşık 5 dakika kaldı");
    }

    #[test]
    fn finished_videos_tell_how_long_the_others_take() {
        let mut speeds = Speeds::default();
        assert_eq!(
            (speeds.expect(None), speeds.expect(Some(9.0))),
            (None, None)
        );
        // A project says nothing about how long a game lasts.
        speeds.learn(10.0, 40.0, false);
        assert_eq!(speeds.expect(None), None);
        assert_eq!(speeds.expect(Some(20.0)), Some(5.0));
        speeds.learn(20.0, 40.0, true);
        speeds.learn(30.0, 40.0, true);
        assert_eq!(speeds.expect(None), Some(25.0));
        assert_eq!(speeds.expect(Some(20.0)), Some(10.0));
        for _ in 0..REMEMBERED {
            speeds.learn(60.0, 40.0, true);
        }
        assert_eq!(speeds.expect(None), Some(60.0));
    }

    #[test]
    fn the_total_is_told_in_hours_as_well() {
        for (seconds, time) in [
            (0.0, "5 saniye"),
            (61.0, "65 saniye"),
            (91.0, "2 dakika"),
            (3500.0, "59 dakika"),
            (3600.0, "1 saat"),
            (4900.0, "1 saat 25 dakika"),
            (7201.0, "2 saat 5 dakika"),
        ] {
            let text = format!("Toplam yaklaşık {time} kaldı");
            assert_eq!(total_text(Some(seconds)), text);
        }
        assert_eq!(total_text(None), "Toplam kalan süre hesaplanıyor");
    }
}
