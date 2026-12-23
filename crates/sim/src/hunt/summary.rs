use sekans_config::{BallMultiplierConfig, FieldError, GameConfig, ProjectConfig};

use crate::{
    EventKind, FINALE_DURATION, FRAMES_PER_SECOND, Outcome, RunStatus, Simulation, Snapshot,
    TimedEvent,
};

/// Parts of the playing time for which [`GameSummary::growth`] counts the new balls.
pub const GROWTH_PARTS: usize = 10;

const FINALE_FRAMES: u64 = (FINALE_DURATION * FRAMES_PER_SECOND as f32) as u64;

/// What one game is like, without its pictures. All times are seconds of video time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GameSummary {
    pub seed: u64,
    /// Length of the video, including the finale.
    pub video_seconds: f64,
    /// Why the game ended.
    pub outcome: Outcome,
    /// When the goal was reached, if it was.
    pub goal_seconds: Option<f64>,
    /// Whether the balls burst out of the circle.
    pub bursts: bool,
    /// Largest ball count.
    pub most_balls: u32,
    /// Ball count that was asked for.
    pub goal: u32,
    /// How much of the time limit was left at the end. 0 if the time was up.
    pub seconds_left: f64,
    /// Longest time without a new ball before the finale.
    pub longest_pause: f64,
    /// Share of the new balls that came in each tenth of the time before the finale. The sum is 1,
    /// or 0 if there were none.
    pub growth: [f32; GROWTH_PARTS],
}

/// Plays the game of the config and tells what it was like, or everything that is wrong with the
/// config. Much faster than a video, because nothing is drawn.
pub fn summarize(config: &ProjectConfig) -> Result<GameSummary, Vec<FieldError>> {
    let summary = Player::default().play(config, |_| true)?;
    Ok(summary.expect("nothing stops the game"))
}

/// Longest video that the config can give. A game whose time is up is exactly this long.
pub(super) fn longest_video(config: &ProjectConfig) -> f64 {
    seconds(limit_frames(config) + FINALE_FRAMES)
}

/// Frames of the time limit, rounded like in the game.
fn limit_frames(config: &ProjectConfig) -> u64 {
    let GameConfig::BallMultiplier(BallMultiplierConfig { time_limit, .. }) = &config.mode;
    (f64::from(*time_limit) * f64::from(FRAMES_PER_SECOND)).round() as u64
}

fn seconds(frames: u64) -> f64 {
    frames as f64 / f64::from(FRAMES_PER_SECOND)
}

/// Plays one game after the other. Keeps only its memory in between.
#[derive(Default)]
pub(super) struct Player {
    /// Events of the current frame.
    events: Vec<TimedEvent>,
    /// Ball count after each frame.
    counts: Vec<u32>,
    snapshot: Snapshot,
}

impl Player {
    /// Before each frame, `goes_on` gets the shortest length that the video can still have. The
    /// game is given up with `None` when it returns false.
    ///
    /// The finale is not played: its length is fixed and it changes nothing about the result.
    pub fn play(
        &mut self,
        config: &ProjectConfig,
        mut goes_on: impl FnMut(f64) -> bool,
    ) -> Result<Option<GameSummary>, Vec<FieldError>> {
        let mut simulation = Simulation::from_config(config)?;
        simulation.snapshot(&mut self.snapshot);
        let (first, goal) = (self.snapshot.count, self.snapshot.goal);
        self.counts.clear();

        let mut count = first;
        let mut most_balls = first;
        let mut goal_seconds = None;
        let mut last_birth = 0.0;
        let mut longest_pause: f64 = 0.0;
        while simulation.status() == RunStatus::Running {
            // At least the frame that is about to be played comes before the finale.
            if !goes_on(seconds(simulation.frame() + 1 + FINALE_FRAMES)) {
                return Ok(None);
            }
            self.events.clear();
            simulation.advance_frame(&mut self.events);
            for TimedEvent { video_time, event } in &self.events {
                match event.kind {
                    EventKind::Spawn => {
                        longest_pause = longest_pause.max(video_time - last_birth);
                        last_birth = *video_time;
                        count = event.count;
                        most_balls = most_balls.max(count);
                    }
                    EventKind::Goal => goal_seconds = Some(*video_time),
                    EventKind::Finale => longest_pause = longest_pause.max(video_time - last_birth),
                    _ => {}
                }
            }
            self.counts.push(count);
        }

        simulation.snapshot(&mut self.snapshot);
        let finale = self.snapshot.finale.expect("the finale has just started");
        let limit = seconds(limit_frames(config));
        Ok(Some(GameSummary {
            seed: config.seed,
            video_seconds: seconds(simulation.frame() + FINALE_FRAMES),
            outcome: finale.outcome,
            goal_seconds,
            bursts: finale.bursts,
            most_balls,
            goal,
            seconds_left: goal_seconds.map_or(0.0, |goal| (limit - goal).max(0.0)),
            longest_pause,
            growth: growth(first, &self.counts),
        }))
    }
}

/// Spreads the new balls over the parts of the playing time.
fn growth(first: u32, counts: &[u32]) -> [f32; GROWTH_PARTS] {
    let added = counts.last().map_or(0, |last| last - first);
    let mut before = first;
    std::array::from_fn(|part| {
        let end = (counts.len() * (part + 1)).div_ceil(GROWTH_PARTS);
        let count = end.checked_sub(1).map_or(first, |frame| counts[frame]);
        let new = count - before;
        before = count;
        new as f32 / added.max(1) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::small;
    use super::*;

    /// Plays everything and looks at it from the outside.
    fn check(config: &ProjectConfig) -> GameSummary {
        let summary = summarize(config).unwrap();
        let mut simulation = Simulation::from_config(config).unwrap();
        let mut events = Vec::new();
        while !simulation.is_finished() {
            simulation.advance_frame(&mut events);
        }
        let mut last = Snapshot::default();
        simulation.snapshot(&mut last);
        let finale = last.finale.unwrap();
        assert_eq!(summary.seed, config.seed);
        assert_eq!(summary.video_seconds, simulation.video_time());
        assert_eq!(summary.outcome, finale.outcome);
        assert_eq!(summary.bursts, finale.bursts);
        assert_eq!(summary.most_balls, finale.count);
        assert_eq!(summary.goal, last.goal);

        let times = |kind: EventKind| -> Vec<f64> {
            let events = events.iter().filter(|timed| timed.event.kind == kind);
            events.map(|timed| timed.video_time).collect()
        };
        assert_eq!(
            summary.goal_seconds,
            times(EventKind::Goal).first().copied()
        );
        let births = times(EventKind::Spawn);
        let moments = [vec![0.0], births.clone(), times(EventKind::Finale)].concat();
        let pauses = moments.windows(2).map(|pair| pair[1] - pair[0]);
        assert_eq!(summary.longest_pause, pauses.fold(0.0, f64::max));

        assert!((summary.growth.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        let frames = simulation.frame() - FINALE_FRAMES;
        let half = seconds(frames.div_ceil(2));
        let early = births.iter().filter(|&&time| time <= half).count() as f32;
        let share: f32 = summary.growth[..5].iter().sum();
        assert!((share - early / births.len() as f32).abs() < 1e-4);
        summary
    }

    #[test]
    fn a_summary_tells_what_the_whole_game_shows() {
        for seed in 1..=3 {
            let reached = check(&small(seed, |_| {}));
            assert_eq!(reached.outcome, Outcome::GoalReached);
            assert!(reached.bursts);
            let missed = check(&small(seed, |game| game.goal = game.max_balls));
            assert_eq!(missed.outcome, Outcome::TimeUp);
            assert_eq!((missed.bursts, missed.goal_seconds), (false, None));
            assert_eq!(missed.seconds_left, 0.0);
        }
    }

    #[test]
    fn a_game_whose_time_is_up_gives_the_longest_video() {
        for time_limit in [5.0, 5.013, 5.02] {
            let config = small(1, |game| {
                game.goal = game.max_balls;
                game.time_limit = time_limit;
            });
            let summary = summarize(&config).unwrap();
            assert_eq!(summary.outcome, Outcome::TimeUp);
            assert_eq!(summary.video_seconds, longest_video(&config));
        }
    }

    #[test]
    fn growth_is_shared_out_over_the_playing_time() {
        let mut counts = vec![3; 10];
        counts.extend([4; 9]);
        counts.push(7);
        let mut expected = [0.0; GROWTH_PARTS];
        expected[5] = 0.25;
        expected[9] = 0.75;
        assert_eq!(growth(3, &counts), expected);
        assert_eq!(growth(3, &[3; 7]), [0.0; GROWTH_PARTS]);
        assert_eq!(growth(3, &[]), [0.0; GROWTH_PARTS]);
        // Fewer frames than parts.
        assert_eq!(growth(1, &[1, 5]).iter().sum::<f32>(), 1.0);
    }

    #[test]
    fn wrong_settings_are_explained() {
        let config = small(1, |game| game.goal = 0);
        assert_eq!(
            summarize(&config).unwrap_err(),
            config.validate().unwrap_err()
        );
    }
}
