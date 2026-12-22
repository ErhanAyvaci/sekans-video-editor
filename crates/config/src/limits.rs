//! Allowed ranges. Validation and the sliders of the interface both use these.

use std::ops::RangeInclusive;

use crate::{BallMultiplierConfig, BladeMotion, PressDirection};

/// Inner radius of the outer circle, in pixels. It has to equal `Arena::STANDARD.radius` of
/// `sekans-sim`, which this crate cannot see; a test over there compares the two (T1.3).
pub const ARENA_RADIUS: f32 = 400.0;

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
pub const BLADE_COUNT: RangeInclusive<u32> = 0..=12;
/// Radians per second; the sign gives the direction.
pub const BLADE_SPEED: RangeInclusive<f32> = -5.0..=5.0;
/// Pixels. [`BallMultiplierConfig::longest_blade`] gives the end for other settings. The shortest blade is
/// at least as long as the thickest one is wide.
pub const BLADE_LENGTH: RangeInclusive<f32> = 60.0..=742.0;
/// Pixels. [`BallMultiplierConfig::thickest_blade`] gives the end for other motions than a press.
pub const BLADE_THICKNESS: RangeInclusive<f32> = 6.0..=60.0;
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

/// Longest opposed blades, in pixels. They sweep the whole circle before each meeting, and only what
/// lies beyond their tips gets away. With 340 px a quarter of 1000 balls is between them at once and
/// cannot be seen, with 320 px an eighth.
const OPPOSED_REACH: f64 = 320.0;

/// How far the flat top of the table of a press [from the top](PressDirection::FromTop) is below the
/// center of the circle, in pixels. From there on down the circle is solid.
pub const PRESS_TABLE: f32 = 300.0;

/// Most balls of this radius, taken from [`BALL_RADIUS`], that fit into the empty outer circle. See
/// also [`BallMultiplierConfig::ball_capacity`].
pub fn ball_capacity(ball_radius: f32) -> u32 {
    let ratio = f64::from(ARENA_RADIUS) / f64::from(ball_radius);
    (MAX_FILL * ratio * ratio).floor() as u32
}

/// Limits and start values that depend on other settings.
impl BallMultiplierConfig {
    /// Most balls of the chosen size that fit into the circle beside its solid parts.
    pub fn ball_capacity(&self) -> u32 {
        if !self.has_table() {
            return ball_capacity(self.ball_radius);
        }
        let (radius, depth) = (f64::from(ARENA_RADIUS), f64::from(PRESS_TABLE));
        let whole = std::f64::consts::PI * radius * radius;
        let below = radius * radius * (depth / radius).acos() - depth * half_table();
        let ratio = radius / f64::from(self.ball_radius);
        (MAX_FILL * ratio * ratio * (1.0 - below / whole)).floor() as u32
    }

    /// Longest blade for the chosen motion and ball size, in pixels. Balls can still pass between
    /// its tip and the outer circle, and opposed blades do not catch too many balls at once.
    pub fn longest_blade(&self) -> f32 {
        let gap = self.tip_gap();
        let to_circle = f64::from(ARENA_RADIUS) - gap;
        match self.blade_motion {
            BladeMotion::Spin | BladeMotion::Scissors => to_circle as f32,
            BladeMotion::Opposed => to_circle.min(OPPOSED_REACH) as f32,
            // The circle is narrowest where the plate meets the table.
            BladeMotion::Press if self.has_table() => (2.0 * (half_table() - gap)).floor() as f32,
            // Upright and beside the center, so the ends come close to the circle when it is open.
            BladeMotion::Press => {
                let half_thickness = f64::from(*BLADE_THICKNESS.end()) / 2.0;
                let reach = to_circle - half_thickness;
                let half = (reach * reach - PRESS_OPENING * PRESS_OPENING).sqrt();
                // Whole pixels, because nobody needs the rest.
                (2.0 * (half + half_thickness)).floor() as f32
            }
        }
    }

    /// Length that fills the circle well, in pixels: the start value for the chosen motion and ball
    /// size. Never longer than [`longest_blade`](Self::longest_blade).
    pub fn default_blade_length(&self) -> f32 {
        /// Pixels that a blade ends before the circle would get too close, so that balls flow
        /// around the tip.
        const SHORTER: f32 = 10.0;
        let longest = self.longest_blade();
        let around_tip = match self.blade_motion {
            // Ends far from the circle anyway.
            BladeMotion::Opposed => self.longest_reach(),
            _ => longest,
        };
        (((around_tip - SHORTER) / 10.0).floor() * 10.0).min(longest)
    }

    /// Thickest blade for the chosen motion, in pixels. The blades of a press are heavy plates.
    pub fn thickest_blade(&self) -> f32 {
        match self.blade_motion {
            BladeMotion::Press => *BLADE_THICKNESS.end(),
            _ => 40.0,
        }
    }

    /// Start value for the chosen motion, in pixels.
    pub fn default_blade_thickness(&self) -> f32 {
        match self.blade_motion {
            BladeMotion::Press => 44.0,
            _ => 16.0,
        }
    }

    /// Whether the bottom of the circle is the table of a press.
    fn has_table(&self) -> bool {
        self.blade_motion == BladeMotion::Press && self.press_direction == PressDirection::FromTop
    }

    /// Longest blade starting at the center whose tip lets balls pass.
    pub(crate) fn longest_reach(&self) -> f32 {
        (f64::from(ARENA_RADIUS) - self.tip_gap()) as f32
    }

    fn tip_gap(&self) -> f64 {
        MIN_TIP_GAP * 2.0 * f64::from(self.ball_radius)
    }
}

/// Half of the width of the table of a press.
fn half_table() -> f64 {
    let (radius, depth) = (f64::from(ARENA_RADIUS), f64::from(PRESS_TABLE));
    (radius * radius - depth * depth).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every way in which the blades can move.
    const MOTIONS: [(BladeMotion, PressDirection); 5] = [
        (BladeMotion::Spin, PressDirection::FromTop),
        (BladeMotion::Opposed, PressDirection::FromTop),
        (BladeMotion::Scissors, PressDirection::FromTop),
        (BladeMotion::Press, PressDirection::FromTop),
        (BladeMotion::Press, PressDirection::FromSides),
    ];

    fn game(motion: (BladeMotion, PressDirection), ball_radius: f32) -> BallMultiplierConfig {
        BallMultiplierConfig {
            blade_motion: motion.0,
            press_direction: motion.1,
            ball_radius,
            ..BallMultiplierConfig::default()
        }
    }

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
    fn the_table_of_a_press_takes_room_from_the_balls() {
        for motion in MOTIONS {
            let has_table = motion == (BladeMotion::Press, PressDirection::FromTop);
            let capacity = game(motion, 9.0).ball_capacity();
            // The table covers 7.2 % of the circle.
            assert_eq!(capacity, if has_table { 1008 } else { 1086 }, "{motion:?}");
        }
    }

    #[test]
    fn every_ball_size_has_a_usable_ball_count_and_blade_length() {
        for motion in MOTIONS {
            let mut ball_radius = *BALL_RADIUS.start();
            while ball_radius <= *BALL_RADIUS.end() {
                let game = game(motion, ball_radius);
                assert!(game.ball_capacity() > *INITIAL_BALLS.end());
                let (usual, longest) = (game.default_blade_length(), game.longest_blade());
                assert!(BLADE_LENGTH.contains(&longest));
                assert!(BLADE_LENGTH.contains(&usual) && usual <= longest);
                // Long enough to fill the circle.
                assert!(usual > 0.9 * longest, "{usual} of {longest}, {motion:?}");
                ball_radius += 0.1;
            }
        }
    }

    #[test]
    fn the_defaults_fit_the_default_motion() {
        let game = BallMultiplierConfig::default();
        assert_eq!(game.blade_length, game.default_blade_length());
        assert_eq!(game.blade_thickness, game.default_blade_thickness());
        let lengths = MOTIONS.map(|motion| self::game(motion, 9.0).default_blade_length());
        assert_eq!(lengths, [360.0, 320.0, 360.0, 470.0, 690.0]);
    }

    #[test]
    fn balls_pass_the_tip_of_the_longest_blade() {
        for motion in [BladeMotion::Spin, BladeMotion::Scissors] {
            let longest = |radius| game((motion, PressDirection::FromTop), radius).longest_blade();
            assert_eq!(longest(5.0), 388.0);
            assert_eq!(longest(9.0), 378.4);
            assert_eq!(longest(40.0), 304.0);
        }
        // The upright plates reach half their length from the center.
        let sides = game((BladeMotion::Press, PressDirection::FromSides), 40.0);
        assert!(ARENA_RADIUS - sides.longest_blade() / 2.0 >= 1.2 * 80.0);
        // The other plate is as low as the table, where the circle is narrow.
        let top = game((BladeMotion::Press, PressDirection::FromTop), 40.0);
        let half_circle = (ARENA_RADIUS.powi(2) - PRESS_TABLE.powi(2)).sqrt();
        assert!(half_circle - top.longest_blade() / 2.0 >= 1.2 * 80.0);
    }

    #[test]
    fn opposed_blades_stay_short_enough_to_leave_balls_outside() {
        let longest =
            |radius| game((BladeMotion::Opposed, PressDirection::FromTop), radius).longest_blade();
        assert_eq!([2.0, 9.0, 30.0].map(longest), [320.0; 3]);
        // The gap for the largest balls needs even more room.
        assert_eq!(longest(40.0), 304.0);
    }

    #[test]
    fn only_a_press_has_heavy_plates() {
        for motion in MOTIONS {
            let game = game(motion, 9.0);
            let is_press = motion.0 == BladeMotion::Press;
            let expected = if is_press { (44.0, 60.0) } else { (16.0, 40.0) };
            let found = (game.default_blade_thickness(), game.thickest_blade());
            assert_eq!(found, expected, "{motion:?}");
        }
    }

    #[test]
    fn no_blade_is_wider_than_long() {
        assert!(BLADE_LENGTH.start() >= BLADE_THICKNESS.end());
    }
}
