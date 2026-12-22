use sekans_config::TextConfig;
use sekans_sim::{FINALE_RESULT_AT, Snapshot};

use crate::overlay::Texts;

/// A text on the screen and when it can be seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    /// Exactly as drawn: with the number filled in and without characters that the font lacks.
    pub text: String,
    /// Second of the video in which the text appears.
    pub start: f64,
    /// Second of the video in which it disappears.
    pub end: f64,
}

/// Lists the texts of a video in the order in which they appear: title, subtitle and result.
///
/// The counter is left out, because it changes all the time. `last` is a snapshot taken after the
/// run and `duration` is `Simulation::video_time()` at the same moment. Texts that were never
/// drawn are missing.
pub fn captions(texts: &TextConfig, last: &Snapshot, duration: f64) -> Vec<Caption> {
    let mut drawn = Texts::new();
    drawn.set(texts);
    let mut captions = vec![
        (drawn.title(last.goal), 0.0),
        (drawn.subtitle(last.goal), 0.0),
    ];
    if let Some(finale) = last.finale {
        let start = duration - f64::from(finale.elapsed) + f64::from(FINALE_RESULT_AT);
        captions.push((drawn.result(finale.outcome, finale.count), start));
    }
    captions
        .into_iter()
        .filter(|(text, start)| !text.is_empty() && *start < duration)
        .map(|(text, start)| Caption {
            text,
            start: start.max(0.0),
            end: duration,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use sekans_sim::{FINALE_DURATION, Finale, Outcome};

    use super::*;

    fn last(outcome: Outcome, count: u32, elapsed: f32) -> Snapshot {
        Snapshot {
            goal: 500,
            count,
            finale: Some(Finale {
                outcome,
                bursts: false,
                count,
                elapsed,
            }),
            ..Snapshot::default()
        }
    }

    #[test]
    fn captions_follow_the_finale() {
        let texts = TextConfig {
            title: "{sayı} topa ulaşabilir mi? 🎱".to_owned(),
            ..TextConfig::default()
        };
        let list = captions(&texts, &last(Outcome::TimeUp, 742, FINALE_DURATION), 32.5);
        let expected = [
            ("500 topa ulaşabilir mi?", 0.0),
            ("Her çarpma yeni bir top ekler", 0.0),
            ("SÜRE BİTTİ: 742", 31.0),
        ]
        .map(|(text, start)| Caption {
            text: text.to_owned(),
            start,
            end: 32.5,
        });
        assert_eq!(list, expected);
    }

    #[test]
    fn texts_that_were_never_seen_are_missing() {
        let texts = TextConfig {
            title: String::new(),
            ..TextConfig::default()
        };
        // Canceled before the result appeared.
        let list = captions(&texts, &last(Outcome::GoalReached, 500, 1.0), 10.0);
        assert_eq!(list.len(), 1);
        assert_eq!(captions(&texts, &Snapshot::default(), 10.0).len(), 1);
    }
}
