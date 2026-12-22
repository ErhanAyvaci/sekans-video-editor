//! Allowed ranges. Validation and the sliders of the interface both use these.

use std::ops::RangeInclusive;

use sekans_styles::Style;

use crate::{BallMultiplierConfig, BurstCondition};

/// Inner radius of the outer circle, in pixels.
pub const ARENA_RADIUS: f32 = sekans_styles::RADIUS;

pub const INITIAL_BALLS: RangeInclusive<u32> = 1..=50;
/// Ends where the smallest balls fill the circle. [`ball_capacity`] gives the end for other sizes.
pub const GOAL: RangeInclusive<u32> = 10..=33_200;
/// The same as for [`GOAL`].
pub const MAX_BALLS: RangeInclusive<u32> = GOAL;
/// Pixels. See [`ball_capacity`] for the number of balls that go with it.
pub const BALL_RADIUS: RangeInclusive<f32> = 2.0..=40.0;
/// Pixels per second squared.
pub const GRAVITY: RangeInclusive<f32> = 0.0..=3000.0;
pub const BOUNCE: RangeInclusive<f32> = 0.0..=1.0;
/// Pixels per second.
pub const MAX_SPEED: RangeInclusive<f32> = 200.0..=2500.0;
/// Pixels per second.
pub const MIN_IMPACT_SPEED: RangeInclusive<f32> = 0.0..=500.0;
/// Seconds.
pub const BALL_COOLDOWN: RangeInclusive<f32> = 0.05..=2.0;
/// Seconds.
pub const TIME_LIMIT: RangeInclusive<f32> = 5.0..=180.0;
pub const VOLUME: RangeInclusive<f32> = 0.0..=1.0;

/// Longest text, in characters.
pub const TEXT_MAX_CHARS: usize = 60;

/// Shortest time between two doublings with [`SpawnRule::DoubleTotal`](crate::SpawnRule), in
/// seconds. It applies to all balls together, on top of the cooldown of each ball.
pub const MIN_DOUBLE_COOLDOWN: f32 = 1.0;

/// Share of the free part of the outer circle that the balls may cover. Measured with 1000 and 4000
/// balls: up to here every style reaches its goal without waiting. With 0.88, turning arms no longer
/// find room for the last balls, and between the plates of a press from the sides it takes long.
const MAX_FILL: f64 = 0.83;
/// The same for large balls, which leave wider gaps. With 0.74, balls that were squeezed by the
/// press from the top stay away for many seconds because there is no room for them.
const MAX_FILL_LARGE: f64 = 0.70;
/// Largest ball for [`MAX_FILL`] and smallest one for [`MAX_FILL_LARGE`], in pixels.
const LARGE_BALLS: [f64; 2] = [12.0, 13.0];
/// The balls may always cover this share of the whole circle, however large the arms are. It was the
/// limit of older versions, so their files stay valid.
const LEAST_FILL: f64 = 0.55;
/// From this share of the [`ball_capacity`](BallMultiplierConfig::ball_capacity) on, the circle
/// counts as full.
const FULL: f64 = 0.82;

/// Most balls of this radius, taken from [`BALL_RADIUS`], that fit into the empty outer circle. See
/// also [`BallMultiplierConfig::ball_capacity`].
pub fn ball_capacity(ball_radius: f32) -> u32 {
    capacity(max_fill(ball_radius), ball_radius)
}

fn max_fill(ball_radius: f32) -> f64 {
    let [small, large] = LARGE_BALLS;
    let share = ((f64::from(ball_radius) - small) / (large - small)).clamp(0.0, 1.0);
    MAX_FILL + share * (MAX_FILL_LARGE - MAX_FILL)
}

fn capacity(fill: f64, ball_radius: f32) -> u32 {
    let ratio = f64::from(ARENA_RADIUS) / f64::from(ball_radius);
    // Whole results must not lose a ball to rounding.
    (fill * ratio * ratio + 1e-6).floor() as u32
}

impl BallMultiplierConfig {
    /// Call this after the user chose another style of the arms instead of `old`. A cooldown that
    /// the user did not touch becomes the one that suits the new style.
    pub fn follow_style(&mut self, old: &Style) {
        if self.ball_cooldown == old.ball_cooldown {
            self.ball_cooldown = self.arms.style().ball_cooldown;
        }
    }

    /// Most balls of the chosen size that fit into the circle beside its solid parts.
    pub fn ball_capacity(&self) -> u32 {
        let free = 1.0 - self.arms.covered(self.ball_radius);
        capacity(
            (max_fill(self.ball_radius) * free).max(LEAST_FILL),
            self.ball_radius,
        )
    }

    /// Fewest balls that fill the circle to the brim, for [`BurstCondition::CircleFull`].
    pub fn full_from(&self) -> u32 {
        (FULL * f64::from(self.ball_capacity())).ceil() as u32
    }

    /// Whether the balls burst out of the circle when they reach the goal. If not, or if the time
    /// is up first, the finale is calm.
    pub fn bursts_at_goal(&self) -> bool {
        match self.burst_condition {
            BurstCondition::CircleFull => self.goal >= self.full_from(),
            BurstCondition::GoalReached => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use sekans_styles::{ALL, ArmConfig};

    use super::*;

    #[test]
    fn bigger_balls_leave_room_for_fewer() {
        for (ball_radius, balls) in [
            (2.0, 33_200),
            (4.0, 8300),
            (5.0, 5312),
            (8.0, 2075),
            (9.0, 1639),
            (10.0, 1328),
            (12.0, 922),
            (13.0, 662),
            (18.0, 345),
            (20.0, 280),
            (40.0, 70),
        ] {
            assert_eq!(ball_capacity(ball_radius), balls, "{ball_radius} px");
        }
        // Nothing but the size of the balls limits their number.
        assert_eq!(ball_capacity(*BALL_RADIUS.start()), *MAX_BALLS.end());
        assert_eq!(GOAL, MAX_BALLS);
    }

    #[test]
    fn solid_parts_take_room_from_the_balls() {
        let capacity = |id| {
            BallMultiplierConfig {
                arms: ArmConfig::new(sekans_styles::find(id).unwrap(), 10.5),
                ..BallMultiplierConfig::default()
            }
            .ball_capacity()
        };
        let capacities = ["spin", "opposed", "scissors", "press"].map(capacity);
        assert_eq!(capacities, [1120, 1178, 1175, 1117]);
    }

    /// The usual sizes of every style next to balls of this size.
    fn games(ball_radius: f32) -> impl Iterator<Item = BallMultiplierConfig> {
        let styles = ALL.iter();
        let variants = styles.flat_map(move |style| ArmConfig::variants(style, ball_radius));
        variants.map(move |arms| BallMultiplierConfig {
            ball_radius,
            arms,
            ..BallMultiplierConfig::default()
        })
    }

    #[test]
    fn the_default_goal_fills_the_circle_with_every_style() {
        let radius = BallMultiplierConfig::default().ball_radius;
        for game in games(radius) {
            let fits = game.full_from()..=game.ball_capacity();
            assert!(fits.contains(&game.goal), "{fits:?}, {:?}", game.arms);
            assert!(game.bursts_at_goal());
        }
    }

    #[test]
    fn only_an_untouched_cooldown_follows_the_style() {
        let [spin, press] = ["spin", "press"].map(|id| sekans_styles::find(id).unwrap());
        for (cooldown, expected) in [(0.45, 2.0), (0.7, 0.7)] {
            let mut game = BallMultiplierConfig {
                arms: ArmConfig::new(press, 10.5),
                ball_cooldown: cooldown,
                ..BallMultiplierConfig::default()
            };
            game.follow_style(spin);
            assert_eq!(game.ball_cooldown, expected);
        }
    }

    #[test]
    fn a_full_circle_is_needed_only_if_the_user_wants_it() {
        let mut game = BallMultiplierConfig::default();
        let full = game.full_from();
        assert!(full < game.ball_capacity());
        for (goal, condition, bursts) in [
            (full, BurstCondition::CircleFull, true),
            (full - 1, BurstCondition::CircleFull, false),
            (full - 1, BurstCondition::GoalReached, true),
            (10, BurstCondition::GoalReached, true),
        ] {
            (game.goal, game.burst_condition) = (goal, condition);
            assert_eq!(game.bursts_at_goal(), bursts, "{goal}, {condition:?}");
        }
    }

    #[test]
    fn what_fitted_in_older_versions_still_fits() {
        for radius in [2.0, 4.3, 9.0, 10.5, 18.0, 40.0] {
            for mut game in games(radius) {
                for (setting, _) in game.arms.clone().iter() {
                    // As large as they get.
                    if let Some(range) = game.arms.number_range(setting, radius) {
                        game.arms.set(setting.id, *range.end());
                    } else if setting.id == "count" {
                        game.arms.set("count", 12u32);
                    }
                }
                let ratio = 400.0 / f64::from(radius);
                let old = (0.55 * ratio * ratio).floor() as u32;
                assert!(game.ball_capacity() >= old, "{game:?}");
            }
        }
        // Broken arms are reported on their own.
        let mut game = BallMultiplierConfig::default();
        for length in [f32::NAN, f32::INFINITY, 1e30, -1e30] {
            game.arms.set("length", length);
            assert!((798..=1204).contains(&game.ball_capacity()), "{length}");
        }
    }

    #[test]
    fn every_style_has_room_for_enough_balls_of_every_size() {
        for arms in ALL.iter().flat_map(|style| ArmConfig::variants(style, 9.0)) {
            for ball_radius in [2.0, 9.0, 25.0, 40.0] {
                let mut game = BallMultiplierConfig {
                    ball_radius,
                    arms: arms.clone(),
                    ..BallMultiplierConfig::default()
                };
                game.arms.renew(sekans_styles::BALL_RADIUS, ball_radius);
                assert!(game.ball_capacity() > *INITIAL_BALLS.end(), "{game:?}");
            }
        }
    }
}
