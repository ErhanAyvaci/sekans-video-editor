use std::fmt;

use sekans_config::SoundConfig;
use sekans_sim::TimedEvent;

use crate::{Cue, Frame, Player, samples};

/// Longest sound that [`mix`] produces, in seconds.
pub const MAX_DURATION: f64 = 600.0;

/// Everything that is heard in one video.
#[derive(Debug, Clone, PartialEq)]
pub struct Score {
    pub cues: Vec<Cue>,
    /// Length of the result in seconds.
    pub duration: f64,
}

impl Score {
    /// `duration` is `Simulation::video_time` after the run.
    pub fn from_events(events: &[TimedEvent], duration: f64) -> Self {
        Self {
            cues: events.iter().filter_map(Cue::from_event).collect(),
            duration,
        }
    }
}

/// Why a [`Score`] cannot be played. `Display` gives the Turkish message for the user.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioError {
    /// The duration is not a number between 0 and [`MAX_DURATION`].
    Duration(f64),
    /// A cue is not a valid time or lies outside of the video.
    CueTime { cue: Cue, duration: f64 },
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duration(duration) => write!(
                f,
                "Ses üretilemedi: süre {duration} s olamaz, en fazla {MAX_DURATION} s olabilir."
            ),
            Self::CueTime { cue, duration } => write!(
                f,
                "Ses üretilemedi: {} s anındaki ses, {duration} s süren videonun dışında kalıyor.",
                cue.time
            ),
        }
    }
}

impl std::error::Error for AudioError {}

/// Renders a whole score with the same [`Player`] as the live preview.
///
/// The end is faded out, so it can be cut there without a click.
pub fn mix(config: &SoundConfig, score: &Score) -> Result<Vec<Frame>, AudioError> {
    let duration = score.duration;
    if !(0.0..=MAX_DURATION).contains(&duration) {
        return Err(AudioError::Duration(duration));
    }
    let length = samples(duration);
    let misplaced = |cue: &&Cue| !(cue.time >= 0.0 && samples(cue.time) <= length);
    if let Some(&cue) = score.cues.iter().find(misplaced) {
        return Err(AudioError::CueTime { cue, duration });
    }
    let mut cues = score.cues.clone();
    cues.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut cues = cues.into_iter().peekable();

    let mut player = Player::new(config);
    player.end_at(duration);
    let length = length as usize;
    let mut out = Vec::with_capacity(length);
    for n in 0..length + Player::LATENCY {
        while let Some(cue) = cues.next_if(|cue| samples(cue.time) <= n as u64) {
            player.push_cue(cue);
        }
        let frame = player.next_frame();
        if n >= Player::LATENCY {
            out.push(frame);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sound;

    fn finale(time: f64, duration: f64) -> Score {
        Score {
            cues: vec![Cue {
                time,
                sound: Sound::Finale,
            }],
            duration,
        }
    }

    #[test]
    fn impossible_durations_are_errors() {
        let config = SoundConfig::default();
        for duration in [f64::NAN, f64::INFINITY, -1.0, 1e300, MAX_DURATION + 1.0] {
            let score = Score {
                cues: Vec::new(),
                duration,
            };
            let error = mix(&config, &score).unwrap_err();
            assert!(matches!(error, AudioError::Duration(_)));
            assert!(error.to_string().contains("süre"));
        }
        assert_eq!(mix(&config, &finale(0.0, 0.0)), Ok(Vec::new()));
    }

    #[test]
    fn a_finale_outside_of_the_video_is_an_error() {
        let config = SoundConfig::default();
        for time in [f64::NAN, f64::INFINITY, -0.5, 1.01] {
            let error = mix(&config, &finale(time, 1.0)).unwrap_err();
            assert!(matches!(error, AudioError::CueTime { .. }), "{time}");
        }
        // The last event of a run may lie exactly on the end.
        assert!(mix(&config, &finale(1.0, 1.0)).is_ok());
    }
}
