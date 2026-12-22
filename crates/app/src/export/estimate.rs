//! How long the export will still take.

use std::collections::VecDeque;

/// Seconds over which the speed is measured.
const WINDOW: f64 = 6.0;
/// Seconds between two measurements.
const PAUSE: f64 = 0.25;
/// Seconds of steady work before the first estimate. The first frames are much slower.
const SETTLING: f64 = 2.0;
/// Seconds that completing the file takes after the last frame.
const FINISHING: f64 = 1.0;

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

    pub fn text(&self) -> String {
        match self.shown {
            None => "Kalan süre hesaplanıyor".to_owned(),
            Some(0..=5) => "Birkaç saniye kaldı".to_owned(),
            Some(seconds @ 6..=90) => format!("Yaklaşık {seconds} saniye kaldı"),
            Some(seconds) => format!("Yaklaşık {} dakika kaldı", seconds.div_ceil(60)),
        }
    }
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
}
