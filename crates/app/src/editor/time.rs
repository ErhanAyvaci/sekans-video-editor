//! Times as the user reads and types them: minutes:seconds,frames.

use sekans_sim::FRAMES_PER_SECOND;

const SECOND: u64 = FRAMES_PER_SECOND as u64;

/// `0:03,12` is frame 12 of second 3.
pub fn format(frames: u64) -> String {
    format!("{},{:02}", format_seconds(frames), frames % SECOND)
}

/// Without the frames.
pub fn format_seconds(frames: u64) -> String {
    let seconds = frames / SECOND;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Minutes and frames may be left out: `3` is three seconds.
pub fn parse(text: &str) -> Option<u64> {
    let number = |text: &str| -> Option<u64> {
        let text = text.trim();
        // Refuses signs, which the standard library would read.
        let is_plain = (1..=6).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        is_plain.then(|| text.parse().ok())?
    };
    let (minutes, rest) = match text.split_once(':') {
        Some((minutes, rest)) => (number(minutes)?, rest),
        None => (0, text),
    };
    let (seconds, frames) = match rest.split_once([',', '.']) {
        Some((seconds, frames)) => (number(seconds)?, number(frames)?),
        None => (number(rest)?, 0),
    };
    Some((minutes * 60 + seconds) * SECOND + frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_the_way_they_are_written() {
        for (frames, text) in [
            (0, "0:00,00"),
            (59, "0:00,59"),
            (192, "0:03,12"),
            (36_061, "10:01,01"),
        ] {
            assert_eq!(format(frames), text);
            assert_eq!(parse(text), Some(frames));
        }
        assert_eq!(parse(" 3 "), Some(180));
        assert_eq!(parse("1:05"), Some(3900));
        assert_eq!(parse("90,5"), Some(5405));
        for text in ["", ":", "1:", "-3", "+3", "x", "1:2:3", "3,", "99999999"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
