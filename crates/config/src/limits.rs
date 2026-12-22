//! Allowed ranges. Validation and the sliders of the interface both use these.

use std::ops::RangeInclusive;

use crate::BladeMotion;

/// Inner radius of the outer circle, in pixels. It has to equal `Arena::STANDARD.radius` of
/// `sekans-sim`, which this crate cannot see; a test over there compares the two (T1.3).
pub const ARENA_RADIUS: f32 = 400.0;

pub const INITIAL_BALLS: RangeInclusive<u32> = 1..=50;
pub const GOAL: RangeInclusive<u32> = 10..=40000;
pub const MAX_BALLS: RangeInclusive<u32> = 10..=40000;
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
pub const BLADE_COUNT: RangeInclusive<u32> = 0..=12;
/// Radians per second; the sign gives the direction.
pub const BLADE_SPEED: RangeInclusive<f32> = -5.0..=5.0;
/// Pixels. [`longest_blade`] gives the end for a certain motion and ball size. The shortest blade is
/// longer than the thickest one is wide.
pub const BLADE_LENGTH: RangeInclusive<f32> = 60.0..=730.0;
/// Pixels.
pub const BLADE_THICKNESS: RangeInclusive<f32> = 6.0..=40.0;
/// Seconds.
pub const SQUEEZE_DURATION: RangeInclusive<f32> = 1.0..=10.0;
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

/// Space between the tip of a blade and the outer circle, in ball diameters. With less, balls get
/// stuck there.
const MIN_TIP_GAP: f64 = 1.2;

/// Distance of each open press blade from the center that even the longest ones reach, in pixels.
const PRESS_OPENING: f64 = 130.0;

/// Most balls of this radius, taken from [`BALL_RADIUS`], that fit into the outer circle. For tiny
/// balls this is more than [`MAX_BALLS`] allows.
pub fn ball_capacity(ball_radius: f32) -> u32 {
    let ratio = f64::from(ARENA_RADIUS) / f64::from(ball_radius);
    (std::env::var("FILL").map_or(MAX_FILL, |v| v.parse().unwrap()) * ratio * ratio).floor() as u32
}

/// Longest blade that still lets balls of this radius pass between its tip and the outer circle, in
/// pixels.
pub fn longest_blade(motion: BladeMotion, ball_radius: f32) -> f32 {
    let gap = MIN_TIP_GAP * 2.0 * f64::from(ball_radius);
    match motion {
        BladeMotion::Spin | BladeMotion::Opposed | BladeMotion::Scissors => {
            (f64::from(ARENA_RADIUS) - gap) as f32
        }
        // Upright and beside the center, so the ends come close to the circle when it is open.
        BladeMotion::Press => {
            let half_thickness = f64::from(*BLADE_THICKNESS.end()) / 2.0;
            let reach = f64::from(ARENA_RADIUS) - gap - half_thickness;
            let half = (reach * reach - PRESS_OPENING * PRESS_OPENING).sqrt();
            // Whole pixels, because nobody needs the rest.
            (2.0 * (half + half_thickness)).floor() as f32
        }
    }
}

/// Length that fills the circle well, in pixels: the start value for this motion and ball size.
/// Never longer than [`longest_blade`].
pub fn default_blade_length(motion: BladeMotion, ball_radius: f32) -> f32 {
    /// Pixels that a blade ends before the longest one, so that balls flow around the tip.
    const SHORTER: f32 = 10.0;
    ((longest_blade(motion, ball_radius) - SHORTER) / 10.0).floor() * 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bigger_balls_leave_room_for_fewer() {
        // Whole results must not lose a ball to rounding.
        for (ball_radius, balls) in [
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
    }

    #[test]
    fn every_ball_size_has_a_usable_ball_count_and_blade_length() {
        let mut ball_radius = *BALL_RADIUS.start();
        while ball_radius <= *BALL_RADIUS.end() {
            assert!(ball_capacity(ball_radius) > *INITIAL_BALLS.end());
            for motion in BladeMotion::ALL {
                assert!(BLADE_LENGTH.contains(&longest_blade(motion, ball_radius)));
            }
            ball_radius += 0.1;
        }
    }

    #[test]
    fn balls_pass_the_tip_of_the_longest_blade() {
        for motion in [BladeMotion::Spin, BladeMotion::Scissors] {
            assert_eq!(longest_blade(motion, 5.0), 388.0);
            assert_eq!(longest_blade(motion, 9.0), 378.4);
            assert_eq!(longest_blade(motion, 40.0), 304.0);
        }
        // The press blade stands upright, so it reaches half its length from the center.
        let gap = ARENA_RADIUS - longest_blade(BladeMotion::Press, 40.0) / 2.0;
        assert!(gap >= 1.2 * 80.0);
    }

    #[test]
    fn no_blade_is_wider_than_long() {
        assert!(BLADE_LENGTH.start() > BLADE_THICKNESS.end());
    }
}
