use std::fmt::Write;

/// A text shown on screen, with its times in seconds from the start of the video.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenText {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Lists what is said and shown in the video: the content of `_replikler.txt`, also shown in
/// the app. `duration` is the length of the video in seconds.
///
/// Texts are sorted by start time and cut at the end of the video. Empty texts are left out and
/// the lines of one text are joined, so that every text is one line.
pub fn script_text(texts: &[ScreenText], duration: f64) -> String {
    let mut shown: Vec<(f64, f64, String)> = texts
        .iter()
        .map(|item| {
            let [start, end] = [item.start, item.end].map(|time| time.max(0.0).min(duration));
            (start, end, single_line(&item.text))
        })
        .filter(|(start, end, text)| start < end && !text.is_empty())
        .collect();
    shown.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut script = format!("Video süresi: {}\n", timestamp(duration));
    for (start, end, text) in shown {
        let (start, end) = (timestamp(start), timestamp(end));
        // Writing to a string cannot fail.
        let _ = writeln!(script, "[{start} - {end}] (Ekran yazısı) {text}");
    }
    script.push_str("Konuşma: Yok\n");
    script
}

/// `MM:SS.t`. Rounded before it is split, so 59.96 becomes 01:00.0 and not 00:60.0.
fn timestamp(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let (minutes, rest) = (tenths / 600, tenths % 600);
    format!("{minutes:02}:{:02}.{}", rest / 10, rest % 10)
}

fn single_line(text: &str) -> String {
    text.split(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str, start: f64, end: f64) -> ScreenText {
        ScreenText {
            text: text.into(),
            start,
            end,
        }
    }

    #[test]
    fn matches_the_example_in_the_plan() {
        let texts = [
            text("1000 topa ulaşabilir mi?", 0.0, 3.0),
            text("1000 TOPA ULAŞTI!", 29.0, 32.5),
        ];
        let expected = "\
Video süresi: 00:32.5
[00:00.0 - 00:03.0] (Ekran yazısı) 1000 topa ulaşabilir mi?
[00:29.0 - 00:32.5] (Ekran yazısı) 1000 TOPA ULAŞTI!
Konuşma: Yok
";
        assert_eq!(script_text(&texts, 32.5), expected);
    }

    #[test]
    fn a_video_without_texts_still_has_a_script() {
        let expected = "Video süresi: 00:05.0\nKonuşma: Yok\n";
        assert_eq!(script_text(&[], 5.0), expected);
        let nothing = [text("", 0.0, 1.0), text(" \r\n\t ", 0.0, 1.0)];
        assert_eq!(script_text(&nothing, 5.0), expected);
    }

    #[test]
    fn every_text_is_one_line() {
        let texts = [text("  ilk satır \r\n\n ikinci\u{2028}üçüncü\n", 0.0, 1.0)];
        let script = script_text(&texts, 5.0);
        assert!(script.contains("(Ekran yazısı) ilk satır ikinci üçüncü\n"));
        assert_eq!(script.lines().count(), 3);
    }

    #[test]
    fn texts_are_sorted_and_cut_at_the_end_of_the_video() {
        let texts = [
            text("son", 4.0, 99.0),
            text("sonradan", 5.0, 6.0),
            text("bozuk", f64::NAN, f64::NAN),
            text("ilk", -1.0, 2.0),
        ];
        let expected = "\
Video süresi: 00:05.0
[00:00.0 - 00:02.0] (Ekran yazısı) ilk
[00:04.0 - 00:05.0] (Ekran yazısı) son
Konuşma: Yok
";
        assert_eq!(script_text(&texts, 5.0), expected);
    }

    #[test]
    fn times_round_across_a_minute() {
        assert_eq!(timestamp(59.94), "00:59.9");
        assert_eq!(timestamp(59.96), "01:00.0");
        assert_eq!(timestamp(754.25), "12:34.3");
        assert_eq!(timestamp(f64::NAN), "00:00.0");
    }
}
