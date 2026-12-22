//! Allowed ranges. Validation and the sliders of the interface both use these.

use std::ops::RangeInclusive;

use crate::BallMultiplierConfig;

/// Inner radius of the outer circle, in pixels.
pub const ARENA_RADIUS: f32 = sekans_styles::RADIUS;

pub const INITIAL_BALLS: RangeInclusive<u32> = 1..=50;
/// Ends where the smallest balls fill the circle. [`ball_capacity`] gives the end for other sizes.
pub const GOAL: RangeInclusive<u32> = 10..=22_000;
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

/// Share of the outer circle that the balls may cover.
const MAX_FILL: f64 = 0.55;

/// Most balls of this radius, taken from [`BALL_RADIUS`], that fit into the empty outer circle. See
/// also [`BallMultiplierConfig::ball_capacity`].
pub fn ball_capacity(ball_radius: f32) -> u32 {
    let ratio = f64::from(ARENA_RADIUS) / f64::from(ball_radius);
    (MAX_FILL * ratio * ratio).floor() as u32
}

impl BallMultiplierConfig {
    /// Most balls of the chosen size that fit into the circle beside its solid parts.
    pub fn ball_capacity(&self) -> u32 {
        let ratio = f64::from(ARENA_RADIUS) / f64::from(self.ball_radius);
        let covered = self.arms.covered(self.ball_radius);
        (MAX_FILL * ratio * ratio * (1.0 - covered)).floor() as u32
    }
}

#[cfg(test)]
mod tests {
    use sekans_styles::{ALL, ArmConfig};

    use super::*;

    #[test]
    fn bigger_balls_leave_room_for_fewer() {
        // Whole results must not lose a ball to rounding.
        for (ball_radius, balls) in [
            (2.0, 22_000),
            (4.0, 5500),
            (5.0, 3520),
            (8.0, 1375),
            (9.0, 1086),
            (10.0, 880),
            (18.0, 271),
            (20.0, 220),
            (40.0, 55),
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
                arms: ArmConfig::new(sekans_styles::find(id).unwrap(), 9.0),
                ..BallMultiplierConfig::default()
            }
            .ball_capacity()
        };
        assert_eq!(["spin", "press"].map(capacity), [1086, 1008]);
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
