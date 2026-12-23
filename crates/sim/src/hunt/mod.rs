//! Looks for the seeds that give the most exciting videos.
//!
//! Every seed of the range is played without drawing anything, on several threads. The results
//! depend only on the config and the request, never on the threads or the time they take.

mod score;
mod summary;

use std::fmt;
use std::num::NonZeroUsize;
use std::ops::RangeInclusive;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;

use sekans_config::{FieldError, GameConfig, ProjectConfig};

pub use score::Reason;
pub use summary::{GROWTH_PARTS, GameSummary, summarize};

use score::{Rejection, decimal};
use summary::Player;

/// How the game should end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ending {
    /// The goal is reached and the balls burst out of the circle.
    Burst,
    /// Every ending is fine.
    #[default]
    Any,
    /// The time is up just before the goal.
    NearMiss,
}

/// What to look for. The default takes every length and ending.
#[derive(Debug, Clone, PartialEq)]
pub struct HuntRequest {
    pub first_seed: u64,
    /// Number of seeds to play. The seeds end at `u64::MAX`.
    pub count: u32,
    /// Wanted length of the video in seconds, including the finale. Videos that miss it by a few
    /// seconds lose points, others are no results. The end may be infinite.
    pub video_seconds: RangeInclusive<f64>,
    pub ending: Ending,
    /// Most results to keep.
    pub top: usize,
    /// Games that are played at the same time. Without it, all processor cores but one are used.
    pub threads: Option<NonZeroUsize>,
}

impl Default for HuntRequest {
    fn default() -> Self {
        Self {
            first_seed: 1,
            count: 200,
            video_seconds: 0.0..=f64::INFINITY,
            ending: Ending::Any,
            top: 10,
            threads: None,
        }
    }
}

/// A game that fits the request.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Above 0 and up to 100.
    pub score: f64,
    pub game: GameSummary,
    /// What the points are for, most important first.
    pub reasons: Vec<Reason>,
}

/// Results so far, and in the end all of them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HuntReport {
    /// Games to play.
    pub total: u32,
    /// Games that are done. Less than `total` at the end if the hunt was cancelled.
    pub played: u32,
    /// Best game first. With equal points the smaller seed comes first.
    pub best: Vec<Found>,
    /// Games that did not fit the request.
    pub rejected: Rejected,
}

/// Number of games that are no results, by reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rejected {
    pub too_short: u32,
    pub too_long: u32,
    pub wrong_ending: u32,
    /// Games that stopped because of a programming error.
    pub failed: u32,
}

/// Why a hunt cannot start. `Display` gives a Turkish message.
#[derive(Debug, Clone, PartialEq)]
pub enum HuntError {
    /// Everything that is wrong with the settings.
    Config(Vec<FieldError>),
    /// The wanted length is not a range.
    EmptyRange,
    /// With these settings, every video is too short.
    AlwaysTooShort {
        /// Longest possible video in seconds.
        longest: f64,
    },
    /// The video of a missed goal always has the same length, which was not asked for.
    NearMissLength {
        /// That length in seconds.
        seconds: f64,
    },
    /// With these settings the balls never burst out.
    NeverBursts,
}

impl fmt::Display for HuntError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(errors) => {
                for (number, error) in errors.iter().enumerate() {
                    let separator = if number == 0 { "" } else { "\n" };
                    write!(f, "{separator}{error}")?;
                }
                Ok(())
            }
            Self::EmptyRange => {
                f.write_str("En kısa video süresi, en uzun video süresinden büyük olamaz.")
            }
            Self::AlwaysTooShort { longest } => write!(
                f,
                "Bu ayarlarla video en çok {} saniye sürer. Süre sınırını artır veya daha kısa \
                 bir video iste.",
                decimal(*longest)
            ),
            Self::NearMissLength { seconds } => write!(
                f,
                "Süresi dolan oyunun videosu bu ayarlarla hep {} saniye sürer. Süre sınırını veya \
                 istediğin video süresini değiştir.",
                decimal(*seconds)
            ),
            Self::NeverBursts => f.write_str(
                "Bu ayarlarla patlama olmaz, çünkü hedefteki top sayısı daireyi doldurmuyor. \
                 Hedefi artır veya patlama koşulunu değiştir.",
            ),
        }
    }
}

impl std::error::Error for HuntError {}

/// Plays the seeds of the request and returns the best ones. Blocks until all are played, so an
/// app calls it on a thread of its own.
///
/// `progress` is called on the calling thread after every game. Once `cancel` is set, the hunt
/// stops within a few frames of the running games and returns what it has.
pub fn hunt(
    config: &ProjectConfig,
    request: &HuntRequest,
    cancel: &AtomicBool,
    progress: impl FnMut(&HuntReport),
) -> Result<HuntReport, HuntError> {
    check(config, request)?;
    let new_player = || {
        let mut player = Player::default();
        let mut config = config.clone();
        move |seed| {
            config.seed = seed;
            play(&mut player, &config, request, cancel)
        }
    };
    Ok(search(request, cancel, new_player, progress))
}

/// Finds out what no seed can change.
fn check(config: &ProjectConfig, request: &HuntRequest) -> Result<(), HuntError> {
    config.validate().map_err(HuntError::Config)?;
    // Also catches numbers that are none.
    if request.video_seconds.is_empty() {
        return Err(HuntError::EmptyRange);
    }
    let GameConfig::BallMultiplier(game) = &config.mode;
    if request.ending == Ending::Burst && !game.bursts_at_goal() {
        return Err(HuntError::NeverBursts);
    }
    let longest = summary::longest_video(config);
    match score::reject_length(request, longest) {
        Some(_) if request.ending == Ending::NearMiss => {
            Err(HuntError::NearMissLength { seconds: longest })
        }
        Some(Rejection::TooShort) => Err(HuntError::AlwaysTooShort { longest }),
        _ => Ok(()),
    }
}

/// What became of one game.
enum Played {
    Found(Found),
    Rejected(Rejection),
    Failed,
    Cancelled,
}

fn play(
    player: &mut Player,
    config: &ProjectConfig,
    request: &HuntRequest,
    cancel: &AtomicBool,
) -> Played {
    let mut cancelled = false;
    let summary = player.play(config, |shortest| {
        cancelled = cancel.load(Ordering::Relaxed);
        // The video only gets longer from here on.
        !cancelled && score::reject_length(request, shortest) != Some(Rejection::TooLong)
    });
    match summary {
        Ok(Some(game)) => match score::rate(&game, request) {
            Ok((score, reasons)) => Played::Found(Found {
                score,
                game,
                reasons,
            }),
            Err(rejection) => Played::Rejected(rejection),
        },
        Ok(None) if cancelled => Played::Cancelled,
        Ok(None) => Played::Rejected(Rejection::TooLong),
        // The settings were checked and the seed has no wrong values.
        Err(_) => Played::Failed,
    }
}

/// Spreads the seeds over the threads and collects the results. Each thread gets a player of its
/// own.
fn search<P: FnMut(u64) -> Played>(
    request: &HuntRequest,
    cancel: &AtomicBool,
    new_player: impl Fn() -> P + Sync,
    mut progress: impl FnMut(&HuntReport),
) -> HuntReport {
    let seeds_left = (u64::MAX - request.first_seed).saturating_add(1);
    let total = u32::try_from(seeds_left).map_or(request.count, |left| left.min(request.count));
    let mut report = HuntReport {
        total,
        ..HuntReport::default()
    };
    let threads = request
        .threads
        .map_or_else(default_threads, NonZeroUsize::get);
    let next = AtomicU32::new(0);
    thread::scope(|scope| {
        let (sender, results) = mpsc::channel();
        for _ in 0..threads.min(total as usize) {
            let (sender, next, new_player) = (sender.clone(), &next, &new_player);
            scope.spawn(move || {
                let mut player = new_player();
                while !cancel.load(Ordering::Relaxed) {
                    // Stops at the end, so that the number cannot overflow.
                    let index = next.try_update(Ordering::Relaxed, Ordering::Relaxed, |index| {
                        (index < total).then_some(index + 1)
                    });
                    let Ok(index) = index else { break };
                    let seed = request.first_seed + u64::from(index);
                    // The player starts every game from scratch, so a failed one leaves no traces.
                    let played = catch_unwind(AssertUnwindSafe(|| player(seed)));
                    let played = played.unwrap_or(Played::Failed);
                    // Nobody listens any more if `progress` panicked.
                    if matches!(played, Played::Cancelled) || sender.send(played).is_err() {
                        break;
                    }
                }
            });
        }
        // The loop ends when the last thread is done.
        drop(sender);
        for played in results {
            report.add(played, request.top);
            progress(&report);
        }
    });
    report
}

/// Leaves one core to the preview and to other programs.
fn default_threads() -> usize {
    let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    (cores - 1).max(1)
}

impl HuntReport {
    fn add(&mut self, played: Played, top: usize) {
        self.played += 1;
        match played {
            Played::Found(found) => {
                let is_better = |other: &Found| {
                    let order = other.score.total_cmp(&found.score);
                    order.then(found.game.seed.cmp(&other.game.seed)).is_gt()
                };
                let place = self.best.partition_point(is_better);
                if place < top {
                    self.best.insert(place, found);
                    self.best.truncate(top);
                }
            }
            Played::Rejected(Rejection::TooShort) => self.rejected.too_short += 1,
            Played::Rejected(Rejection::TooLong) => self.rejected.too_long += 1,
            Played::Rejected(Rejection::WrongEnding) => self.rejected.wrong_ending += 1,
            Played::Failed => self.rejected.failed += 1,
            Played::Cancelled => unreachable!("cancelled games are not reported"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sekans_config::{BallMultiplierConfig, BurstCondition};

    use super::*;

    /// A game of a few seconds that reaches its goal and bursts.
    pub(super) fn small(
        seed: u64,
        change: impl FnOnce(&mut BallMultiplierConfig),
    ) -> ProjectConfig {
        let mut config = ProjectConfig {
            seed,
            ..ProjectConfig::default()
        };
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        game.goal = 30;
        game.initial_balls = 3;
        game.burst_condition = BurstCondition::GoalReached;
        game.time_limit = 12.0;
        change(game);
        config
    }

    fn threads(number: usize) -> Option<NonZeroUsize> {
        NonZeroUsize::new(number)
    }

    fn run(config: &ProjectConfig, request: &HuntRequest) -> HuntReport {
        hunt(config, request, &AtomicBool::new(false), |_| {}).unwrap()
    }

    #[test]
    fn the_number_of_threads_changes_nothing() {
        let config = small(0, |_| {});
        let mut request = HuntRequest {
            first_seed: 5,
            count: 40,
            top: 40,
            ending: Ending::Burst,
            // Some games are too long, some too short.
            video_seconds: 7.0..=7.5,
            ..HuntRequest::default()
        };
        let [one, two, eight] = [1, 2, 8].map(|number| {
            request.threads = threads(number);
            run(&config, &request)
        });
        assert_eq!(one, two);
        assert_eq!(one, eight);
        assert_eq!((one.total, one.played), (40, 40));
        assert!(one.best.len() > 5);
        let sorted = |a: &Found, b: &Found| a.score >= b.score;
        assert!(one.best.is_sorted_by(sorted));

        // The best ones are the same when fewer are kept.
        request.top = 3;
        assert_eq!(run(&config, &request).best, one.best[..3]);
        // Playing a seed again gives what was promised.
        for found in &one.best[..3] {
            let again = summarize(&ProjectConfig {
                seed: found.game.seed,
                ..config.clone()
            });
            assert_eq!(again.as_ref(), Ok(&found.game));
        }
    }

    #[test]
    fn giving_up_early_does_not_change_the_results() {
        let config = small(0, |_| {});
        let request = HuntRequest {
            count: 30,
            top: 30,
            // Only the shorter half is within the tolerance.
            video_seconds: 0.0..=2.0,
            ..HuntRequest::default()
        };
        let report = run(&config, &request);
        assert!(report.rejected.too_long > 0 && !report.best.is_empty());
        let mut slow = HuntReport {
            total: 30,
            ..HuntReport::default()
        };
        for seed in 1..=30 {
            let game = summarize(&small(seed, |_| {})).unwrap();
            let played = match score::rate(&game, &request) {
                Ok((score, reasons)) => Played::Found(Found {
                    score,
                    game,
                    reasons,
                }),
                Err(rejection) => Played::Rejected(rejection),
            };
            slow.add(played, 30);
        }
        assert_eq!(report, slow);
    }

    #[test]
    fn near_misses_are_found() {
        let config = small(0, |game| {
            game.goal = 50;
            game.time_limit = 5.0;
        });
        let request = HuntRequest {
            count: 60,
            top: 5,
            ending: Ending::NearMiss,
            ..HuntRequest::default()
        };
        let report = run(&config, &request);
        assert!(!report.best.is_empty());
        for found in &report.best {
            assert!((41..50).contains(&found.game.most_balls));
            assert!(matches!(found.reasons[0], Reason::NearMiss { .. }));
        }
        assert!(report.rejected.wrong_ending > 0);
    }

    fn found(seed: u64, score: f64) -> Played {
        let mut game = summarize(&small(1, |game| game.goal = 10)).unwrap();
        game.seed = seed;
        Played::Found(Found {
            score,
            game,
            reasons: Vec::new(),
        })
    }

    #[test]
    fn with_equal_points_the_smaller_seed_comes_first() {
        let mut report = HuntReport::default();
        for (seed, score) in [(4, 50.0), (9, 70.0), (2, 50.0), (3, 50.0), (1, 40.0)] {
            report.add(found(seed, score), 4);
        }
        let seeds: Vec<_> = report.best.iter().map(|found| found.game.seed).collect();
        assert_eq!(seeds, [9, 2, 3, 4]);
        report.add(found(5, 90.0), 0);
        assert_eq!(report.played, 6);
    }

    #[test]
    fn a_game_that_panics_does_not_stop_the_others() {
        let request = HuntRequest {
            count: 9,
            threads: threads(2),
            ..HuntRequest::default()
        };
        let player = || {
            |seed: u64| {
                // Unlike `panic!`, this prints nothing.
                if seed.is_multiple_of(3) {
                    std::panic::resume_unwind(Box::new("wrong"));
                }
                Played::Rejected(Rejection::TooShort)
            }
        };
        let report = search(&request, &AtomicBool::new(false), player, |_| {});
        assert_eq!(report.played, 9);
        assert_eq!((report.rejected.failed, report.rejected.too_short), (3, 6));
    }

    #[test]
    fn progress_is_told_after_every_game() {
        let config = small(0, |game| game.goal = 10);
        let request = HuntRequest {
            count: 6,
            top: 2,
            ..HuntRequest::default()
        };
        let mut told = Vec::new();
        let report = hunt(&config, &request, &AtomicBool::new(false), |report| {
            told.push(report.clone());
        })
        .unwrap();
        let played: Vec<_> = told.iter().map(|report| report.played).collect();
        assert_eq!(played, [1, 2, 3, 4, 5, 6]);
        assert_eq!(told.last(), Some(&report));
        assert_eq!(report.best.len(), 2);
    }

    #[test]
    fn a_cancelled_hunt_ends_at_once_and_keeps_its_results() {
        // Every game would take much longer.
        let config = small(0, |game| {
            game.goal = game.max_balls;
            game.time_limit = 180.0;
        });
        let request = HuntRequest {
            count: 1000,
            threads: threads(2),
            ..HuntRequest::default()
        };
        let cancel = AtomicBool::new(false);
        let took = thread::scope(|scope| {
            let hunt = scope.spawn(|| hunt(&config, &request, &cancel, |_| {}).unwrap());
            thread::sleep(Duration::from_millis(30));
            cancel.store(true, Ordering::Relaxed);
            let start = Instant::now();
            let report = hunt.join().unwrap();
            assert!(report.played < 1000);
            start.elapsed()
        });
        // Generous, because the computer may be busy.
        assert!(took < Duration::from_millis(500), "{took:?}");

        let config = small(0, |game| game.goal = 10);
        let cancel = AtomicBool::new(false);
        let report = hunt(&config, &request, &cancel, |report| {
            if report.played == 3 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert!((3..1000).contains(&report.played));
        assert!(report.best.len() >= 3);
    }

    #[test]
    fn the_seeds_end_at_the_largest_number() {
        let config = small(0, |game| game.goal = 10);
        let request = HuntRequest {
            first_seed: u64::MAX - 1,
            count: 50,
            ..HuntRequest::default()
        };
        let report = run(&config, &request);
        assert_eq!((report.total, report.played), (2, 2));
        let nothing = HuntRequest {
            count: 0,
            ..request
        };
        assert_eq!(run(&config, &nothing), HuntReport::default());
    }

    #[test]
    fn what_no_seed_can_give_is_an_error() {
        let refused = |config: &ProjectConfig, request: HuntRequest| {
            hunt(config, &request, &AtomicBool::new(false), |_| {}).unwrap_err()
        };
        let with = |ending, video_seconds| HuntRequest {
            ending,
            video_seconds,
            ..HuntRequest::default()
        };
        let any = 0.0..=f64::INFINITY;

        let wrong = small(1, |game| game.goal = 0);
        let errors = wrong.validate().unwrap_err();
        let error = refused(&wrong, HuntRequest::default());
        assert_eq!(error, HuntError::Config(errors.clone()));
        assert!(error.to_string().contains(&errors[0].to_string()));

        let config = small(1, |_| {});
        let backwards = 40.0..=30.0;
        for range in [backwards, f64::NAN..=30.0] {
            let error = refused(&config, with(Ending::Any, range));
            assert_eq!(error, HuntError::EmptyRange);
        }
        assert_eq!(
            refused(&config, with(Ending::Burst, 30.0..=45.0)),
            HuntError::AlwaysTooShort { longest: 15.0 }
        );
        for range in [30.0..=45.0, 3.0..=6.0] {
            assert_eq!(
                refused(&config, with(Ending::NearMiss, range)),
                HuntError::NearMissLength { seconds: 15.0 }
            );
        }
        let calm = small(1, |game| {
            game.burst_condition = BurstCondition::CircleFull;
        });
        let error = refused(&calm, with(Ending::Burst, any));
        assert_eq!(error, HuntError::NeverBursts);
    }
}
