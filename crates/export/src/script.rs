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
    let texts = texts.iter().map(|text| (Line::Shown, text));
    write_script(texts, false, duration)
}

/// How a line of the script reaches the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Line {
    Shown,
    Spoken,
}

/// [`script_text`] for a video that may have voices. `has_voice` tells whether someone speaks,
/// also if nobody has written down what is said.
pub(crate) fn write_script<'a>(
    lines: impl Iterator<Item = (Line, &'a ScreenText)>,
    has_voice: bool,
    duration: f64,
) -> String {
    let mut lines: Vec<(f64, f64, Line, String)> = lines
        .map(|(line, item)| {
            let [start, end] = [item.start, item.end].map(|time| time.max(0.0).min(duration));
            (start, end, line, single_line(&item.text))
        })
        .filter(|(start, end, _, text)| start < end && !text.is_empty())
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut script = format!("Video süresi: {}\n", timestamp(duration));
    let mut is_silent = true;
    for (start, end, line, text) in lines {
        let (start, end) = (timestamp(start), timestamp(end));
        let kind = match line {
            Line::Shown => "(Ekran yazısı)",
            Line::Spoken => "Konuşma:",
        };
        is_silent &= line == Line::Shown;
        // Writing to a string cannot fail.
        let _ = writeln!(script, "[{start} - {end}] {kind} {text}");
    }
    if is_silent {
        script.push_str(if has_voice {
            "Konuşma: Metni girilmemiş\n"
        } else {
            "Konuşma: Yok\n"
        });
    }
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
    fn spoken_lines_are_told_apart_from_shown_ones() {
        let (shown, said) = (text("Yazı", 1.0, 2.0), text("Merhaba\nmillet", 0.5, 3.0));
        let lines = [(Line::Shown, &shown), (Line::Spoken, &said)];
        let expected = "\
Video süresi: 00:05.0
[00:00.5 - 00:03.0] Konuşma: Merhaba millet
[00:01.0 - 00:02.0] (Ekran yazısı) Yazı
";
        assert_eq!(write_script(lines.into_iter(), true, 5.0), expected);
        let script = write_script(lines.into_iter().take(1), true, 5.0);
        assert!(script.ends_with("Konuşma: Metni girilmemiş\n"));
    }

    #[test]
    fn times_round_across_a_minute() {
        assert_eq!(timestamp(59.94), "00:59.9");
        assert_eq!(timestamp(59.96), "01:00.0");
        assert_eq!(timestamp(754.25), "12:34.3");
        assert_eq!(timestamp(f64::NAN), "00:00.0");
    }
}
