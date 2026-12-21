//! Allowed ranges. Validation and the sliders of the interface both use these.

use std::ops::RangeInclusive;

pub const INITIAL_BALLS: RangeInclusive<u32> = 1..=50;
pub const GOAL: RangeInclusive<u32> = 10..=5000;
pub const MAX_BALLS: RangeInclusive<u32> = 10..=5000;
/// Pixels.
pub const BALL_RADIUS: RangeInclusive<f32> = 6.0..=40.0;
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
/// Pixels.
pub const BLADE_THICKNESS: RangeInclusive<f32> = 6.0..=40.0;
/// Seconds.
pub const TIME_LIMIT: RangeInclusive<f32> = 5.0..=180.0;
pub const VOLUME: RangeInclusive<f32> = 0.0..=1.0;

/// Longest text, in characters.
pub const TEXT_MAX_CHARS: usize = 60;

/// Shortest time between two doublings with [`SpawnRule::DoubleTotal`](crate::SpawnRule), in
/// seconds. It applies to all balls together, on top of the cooldown of each ball.
pub const MIN_DOUBLE_COOLDOWN: f32 = 1.0;
