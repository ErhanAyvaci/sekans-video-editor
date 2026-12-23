use std::fmt;

use super::{Ending, GameSummary, HuntRequest};
use crate::Outcome;

/// Points of a game that is exactly what was asked for, however dull it is. The others add up to
/// 100 with it.
const POINTS_FITTING: f64 = 40.0;
/// Points for a result that stays open until the end.
const POINTS_SUSPENSE: f64 = 25.0;
/// Points for more and more new balls towards the end.
const POINTS_SPEED_UP: f64 = 15.0;
/// Points for never waiting long for the next ball.
const POINTS_LIVELY: f64 = 20.0;

/// So many seconds outside of the wanted length, a video is worth nothing any more.
const LENGTH_TOLERANCE: f64 = 5.0;
/// Share of the goal from which on a missed goal counts as a near miss at all, and at which it
/// could not be nearer.
const NEAR_MISS: [f64; 2] = [0.8, 1.0];
/// Share of the time limit at which reaching the goal is early, and at which it is just in time.
const JUST_IN_TIME: [f64; 2] = [0.5, 0.95];
/// The end of the game for [`SPEED_UP`], in tenths.
const LAST_TENTHS: usize = 3;
/// Share of the new balls in the last three tenths of the game that means slowing down, and that
/// means a strong finish. Even growth gives 0.3.
const SPEED_UP: [f64; 2] = [0.15, 0.6];
/// From which share in the last three tenths on a game is said to speed up, and up to which it is
/// said to slow down. Growth that is nearly even needs no words.
const SPEEDS_UP: f64 = 0.45;
const SLOWS_DOWN: f64 = 0.2;
/// Seconds without a new ball that are boring, and that nobody notices.
const PAUSE: [f64; 2] = [4.0, 0.75];

/// Share of the points from which on a measure is worth a good word, and up to which it is worth a
/// bad one.
const GOOD: f64 = 0.7;
const BAD: f64 = 0.3;

/// Seconds that a video has to miss the wanted length by to be told. Less would be shown as 0,0.
const WORTH_TELLING: f64 = 0.05;

/// Why a game got its points. `Display` gives a short Turkish text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reason {
    /// The goal is reached and the balls burst out.
    Bursts,
    /// The goal is reached, and the finale is calm.
    CalmGoal,
    /// The time is up just before the goal.
    NearMiss {
        /// Balls that were missing.
        missing: u32,
    },
    /// The time is up long before the goal.
    FarFromGoal {
        /// Balls that were missing.
        missing: u32,
    },
    /// The video is a little shorter than wanted.
    TooShort {
        /// Seconds that are missing.
        by: f64,
    },
    /// The video is a little longer than wanted.
    TooLong {
        /// Seconds too many.
        by: f64,
    },
    /// The goal is reached shortly before the time is up.
    JustInTime {
        /// Seconds that were left.
        left: f64,
    },
    /// The goal is reached long before the time is up.
    Early {
        /// Seconds that were left.
        left: f64,
    },
    /// Most new balls come at the end.
    SpeedsUp,
    /// Few new balls come at the end.
    SlowsDown,
    /// There are always new balls.
    NoPauses,
    /// For some time there is no new ball.
    LongPause {
        /// How long.
        seconds: f64,
    },
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Bursts => f.write_str("patlamayla bitiyor"),
            Self::CalmGoal => f.write_str("hedefe ulaşıyor, patlama yok"),
            Self::NearMiss { missing } => write!(f, "hedefi {missing} topla kaçırıyor"),
            Self::FarFromGoal { missing } => write!(f, "hedefe {missing} top eksik kalıyor"),
            Self::TooShort { by } => write!(f, "istenenden {} sn kısa", decimal(by)),
            Self::TooLong { by } => write!(f, "istenenden {} sn uzun", decimal(by)),
            Self::JustInTime { left } => {
                write!(f, "hedefe son anda ulaşıyor ({} sn kala)", decimal(left))
            }
            Self::Early { left } => write!(f, "hedefe erken ulaşıyor ({} sn kala)", decimal(left)),
            Self::SpeedsUp => f.write_str("sona doğru hızlanıyor"),
            Self::SlowsDown => f.write_str("sona doğru yavaşlıyor"),
            Self::NoPauses => f.write_str("hep yeni top geliyor"),
            Self::LongPause { seconds } => {
                write!(f, "{} sn yeni top gelmiyor", decimal(seconds))
            }
        }
    }
}

/// One decimal place, as it is written in Turkish.
pub(super) fn decimal(value: f64) -> String {
    format!("{value:.1}").replace('.', ",")
}

/// Why a game is not among the results at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rejection {
    TooShort,
    TooLong,
    WrongEnding,
}

/// How well a video length fits, 0.0..=1.0.
fn length_fit(request: &HuntRequest, seconds: f64) -> f64 {
    let (least, most) = (*request.video_seconds.start(), *request.video_seconds.end());
    let outside = (least - seconds).max(seconds - most).max(0.0);
    (1.0 - outside / LENGTH_TOLERANCE).max(0.0)
}

/// Whether a video of this length has no chance to be a result, and why.
pub(super) fn reject_length(request: &HuntRequest, seconds: f64) -> Option<Rejection> {
    if length_fit(request, seconds) > 0.0 {
        None
    } else if seconds < *request.video_seconds.start() {
        Some(Rejection::TooShort)
    } else {
        Some(Rejection::TooLong)
    }
}

/// Points from above 0 to 100, and what they are for.
///
/// What was asked for comes first: its fit is a factor for all points, so an exciting game cannot
/// make up for the wrong length.
pub(super) fn rate(
    game: &GameSummary,
    request: &HuntRequest,
) -> Result<(f64, Vec<Reason>), Rejection> {
    if let Some(rejection) = reject_length(request, game.video_seconds) {
        return Err(rejection);
    }
    let reached = game.outcome == Outcome::GoalReached;
    let closeness = between(
        NEAR_MISS,
        f64::from(game.most_balls) / f64::from(game.goal.max(1)),
    );
    let ending_fit = match request.ending {
        Ending::Any => 1.0,
        Ending::Burst => f64::from(u8::from(game.bursts)),
        Ending::NearMiss if reached => 0.0,
        Ending::NearMiss => closeness,
    };
    if ending_fit <= 0.0 {
        return Err(Rejection::WrongEnding);
    }

    let mut reasons = Vec::with_capacity(5);
    let missing = game.goal.saturating_sub(game.most_balls);
    reasons.push(match game.outcome {
        Outcome::GoalReached if game.bursts => Reason::Bursts,
        Outcome::GoalReached => Reason::CalmGoal,
        Outcome::TimeUp if closeness > 0.0 => Reason::NearMiss { missing },
        Outcome::TimeUp => Reason::FarFromGoal { missing },
    });
    let (least, most) = (*request.video_seconds.start(), *request.video_seconds.end());
    let (missing, extra) = (least - game.video_seconds, game.video_seconds - most);
    if missing >= WORTH_TELLING {
        reasons.push(Reason::TooShort { by: missing });
    } else if extra >= WORTH_TELLING {
        reasons.push(Reason::TooLong { by: extra });
    }

    let suspense = match game.goal_seconds {
        Some(goal) => {
            let left = game.seconds_left;
            let suspense = between(JUST_IN_TIME, goal / (goal + left));
            reasons.extend(judge(
                suspense,
                Reason::JustInTime { left },
                Reason::Early { left },
            ));
            suspense
        }
        None => closeness,
    };
    let last_growth: f32 = game.growth[game.growth.len() - LAST_TENTHS..].iter().sum();
    let last_growth = f64::from(last_growth);
    let speed_up = between(SPEED_UP, last_growth);
    if last_growth >= SPEEDS_UP {
        reasons.push(Reason::SpeedsUp);
    } else if last_growth <= SLOWS_DOWN {
        reasons.push(Reason::SlowsDown);
    }
    let lively = between(PAUSE, game.longest_pause);
    let seconds = game.longest_pause;
    reasons.extend(judge(
        lively,
        Reason::NoPauses,
        Reason::LongPause { seconds },
    ));

    let points = POINTS_FITTING
        + POINTS_SUSPENSE * suspense
        + POINTS_SPEED_UP * speed_up
        + POINTS_LIVELY * lively;
    let fit = length_fit(request, game.video_seconds) * ending_fit;
    Ok((points * fit, reasons))
}

/// 0 at the first of the two values, 1 at the second and evenly in between. The second may be the
/// smaller one.
fn between([zero, one]: [f64; 2], value: f64) -> f64 {
    ((value - zero) / (one - zero)).clamp(0.0, 1.0)
}

/// Average games need no words.
fn judge(share: f64, good: Reason, bad: Reason) -> Option<Reason> {
    if share >= GOOD {
        Some(good)
    } else if share <= BAD {
        Some(bad)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reaches its goal at second 34 of 50, grows evenly and is a little boring at the start.
    const GAME: GameSummary = GameSummary {
        seed: 1,
        video_seconds: 37.0,
        outcome: Outcome::GoalReached,
        goal_seconds: Some(34.0),
        bursts: true,
        most_balls: 1000,
        goal: 1000,
        seconds_left: 16.0,
        longest_pause: 2.4,
        growth: [0.1; 10],
    };

    const MISSED: GameSummary = GameSummary {
        video_seconds: 53.0,
        outcome: Outcome::TimeUp,
        goal_seconds: None,
        bursts: false,
        most_balls: 990,
        seconds_left: 0.0,
        ..GAME
    };

    fn request(ending: Ending) -> HuntRequest {
        HuntRequest {
            ending,
            video_seconds: 30.0..=45.0,
            ..HuntRequest::default()
        }
    }

    fn points(game: GameSummary) -> f64 {
        rate(&game, &request(Ending::Burst)).unwrap().0
    }

    #[test]
    fn the_points_add_up_to_100() {
        let sum = POINTS_FITTING + POINTS_SUSPENSE + POINTS_SPEED_UP + POINTS_LIVELY;
        assert_eq!(sum, 100.0);
        let mut growth = [0.0; 10];
        growth[9] = 1.0;
        let best = GameSummary {
            goal_seconds: Some(40.0),
            seconds_left: 0.5,
            longest_pause: 0.5,
            growth,
            ..GAME
        };
        let (score, reasons) = rate(&best, &request(Ending::Burst)).unwrap();
        assert_eq!(score, 100.0);
        let left = 0.5;
        let expected = [
            Reason::Bursts,
            Reason::JustInTime { left },
            Reason::SpeedsUp,
            Reason::NoPauses,
        ];
        assert_eq!(reasons, expected);

        growth = [0.0; 10];
        growth[0] = 1.0;
        let dull = GameSummary {
            goal_seconds: Some(20.0),
            seconds_left: 30.0,
            longest_pause: 9.0,
            growth,
            ..GAME
        };
        let (score, reasons) = rate(&dull, &request(Ending::Burst)).unwrap();
        assert_eq!(score, POINTS_FITTING);
        let expected = [
            Reason::Bursts,
            Reason::Early { left: 30.0 },
            Reason::SlowsDown,
            Reason::LongPause { seconds: 9.0 },
        ];
        assert_eq!(reasons, expected);
    }

    #[test]
    fn each_measure_counts_on_its_own() {
        let usual = points(GAME);
        let late = GameSummary {
            goal_seconds: Some(42.0),
            seconds_left: 8.0,
            ..GAME
        };
        let mut growth = [0.05; 10];
        growth[9] = 0.55;
        let faster = GameSummary { growth, ..GAME };
        let lively = GameSummary {
            longest_pause: 1.5,
            ..GAME
        };
        for better in [late, faster, lively] {
            assert!(points(better) > usual + 1.0, "{better:?}");
        }
    }

    #[test]
    fn a_wrong_length_costs_points_up_to_the_tolerance() {
        let with = |video_seconds| {
            let game = GameSummary {
                video_seconds,
                ..GAME
            };
            rate(&game, &request(Ending::Burst))
        };
        let full = points(GAME);
        for inside in [30.0, 45.0] {
            assert_eq!(with(inside).unwrap().0, full);
        }
        let (score, reasons) = with(27.5).unwrap();
        assert_eq!(score, full / 2.0);
        assert_eq!(reasons[1], Reason::TooShort { by: 2.5 });
        let (score, reasons) = with(46.0).unwrap();
        assert!((score - full * 0.8).abs() < 1e-9);
        assert_eq!(reasons[1], Reason::TooLong { by: 1.0 });
        // A single frame costs hardly anything and is not told.
        let (score, reasons) = with(45.0 + 1.0 / 60.0).unwrap();
        assert!(score < full && score > full * 0.99);
        assert_eq!(reasons, [Reason::Bursts]);
        assert_eq!(with(25.0), Err(Rejection::TooShort));
        assert_eq!(with(50.0), Err(Rejection::TooLong));
    }

    #[test]
    fn only_the_wanted_ending_is_a_result() {
        let any_length = |ending| HuntRequest {
            ending,
            ..HuntRequest::default()
        };
        let score = |game: &GameSummary, ending| {
            let rated = rate(game, &any_length(ending));
            rated.map(|(score, _)| score)
        };
        let calm = GameSummary {
            bursts: false,
            ..GAME
        };
        let hopeless = GameSummary {
            most_balls: 700,
            ..MISSED
        };
        let wrong = Err(Rejection::WrongEnding);
        for game in [&calm, &MISSED, &hopeless] {
            assert_eq!(score(game, Ending::Burst), wrong);
            assert!(score(game, Ending::Any).unwrap() > 0.0);
        }
        for game in [&GAME, &calm, &hopeless] {
            assert_eq!(score(game, Ending::NearMiss), wrong);
        }
        let farther = GameSummary {
            most_balls: 900,
            ..MISSED
        };
        for ending in [Ending::Any, Ending::NearMiss] {
            assert!(score(&MISSED, ending).unwrap() > score(&farther, ending).unwrap());
        }
    }

    #[test]
    fn reasons_are_short_turkish_texts() {
        let (_, reasons) = rate(&MISSED, &HuntRequest::default()).unwrap();
        // Even growth and a usual pause are not worth a word.
        assert_eq!(reasons, [Reason::NearMiss { missing: 10 }]);
        assert_eq!(reasons[0].to_string(), "hedefi 10 topla kaçırıyor");
        let pause = Reason::LongPause { seconds: 3.25 };
        assert_eq!(pause.to_string(), "3,2 sn yeni top gelmiyor");
    }
}
