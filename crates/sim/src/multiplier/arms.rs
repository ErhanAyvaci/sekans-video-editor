use std::f64::consts::TAU;

use sekans_config::{BallMultiplierConfig, BladeMotion};

use crate::physics::Arm;
use crate::{Arena, Blades};

/// Free width between closed arms, in ball diameters.
const CLOSED_GAP: f32 = 1.2;
/// Space between circle and arm ends that lets balls pass, in ball diameters.
const PASSAGE: f32 = 1.2;

/// Shape and motion of the arms. Everything follows from the time alone.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Arms {
    motion: Motion,
    thickness: f32,
    ball_radius: f32,
    hub_radius: f32,
}

/// Lengths go to the center of a round end, so half of the thickness is missing.
#[derive(Debug, Clone, PartialEq)]
enum Motion {
    Spin {
        count: u32,
        speed: f64,
        length: f32,
    },
    /// Two arms that hang from the center like an open pair of scissors.
    Scissors {
        length: f32,
        /// Angle between the vertical and each arm.
        angle: Swing,
        period: f64,
    },
    /// Two upright arms left and right of the center.
    Press {
        half_length: f32,
        /// How far their middle is below the center.
        drop: f32,
        /// Distance between the center of the circle and the middle line of each arm.
        offset: Swing,
        period: f64,
    },
}

/// Moves from open to closed and back, standing still for a moment at both ends.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Swing {
    open: f32,
    closed: f32,
}

impl Swing {
    /// `phase` 0 is open, 0.5 closed and 1 open again.
    fn at(self, phase: f64) -> f32 {
        let opening = 0.5 + 0.5 * (phase * TAU).cos();
        self.closed + (self.open - self.closed) * opening as f32
    }
}

impl Arms {
    /// Needs a valid config.
    pub fn new(config: &BallMultiplierConfig) -> Self {
        let thickness = config.blade_thickness;
        let half = thickness / 2.0;
        let ball_radius = config.ball_radius;
        let length = config.blade_length;
        // Distance of the middle line of a closed arm from the line between the two.
        let closed = half + CLOSED_GAP * ball_radius;
        let period = f64::from(config.squeeze_duration);
        let (motion, hub_radius) = match config.blade_motion {
            BladeMotion::Spin => (
                Motion::Spin {
                    count: config.blade_count,
                    speed: f64::from(config.blade_speed),
                    length: length - half,
                },
                28.0 + half,
            ),
            BladeMotion::Scissors => {
                let length = length - half;
                (
                    Motion::Scissors {
                        length,
                        angle: Swing {
                            open: 80f32.to_radians(),
                            // Between short arms there is never room for a big ball. They still
                            // have to move visibly.
                            closed: (closed / length).min(0.6).asin(),
                        },
                        period,
                    },
                    10.0 + half,
                )
            }
            BladeMotion::Press => {
                let half_length = length / 2.0 - half;
                let open = widest_press(half_length, half, ball_radius, closed);
                // Balls gather at the bottom, so that is where short arms are most useful.
                let lowest = press_reach(PASSAGE * 2.0 * ball_radius, half, open);
                (
                    Motion::Press {
                        half_length,
                        drop: (lowest - half_length).max(0.0),
                        offset: Swing { open, closed },
                        period,
                    },
                    0.0,
                )
            }
        };
        Self {
            motion,
            thickness,
            ball_radius,
            // Short arms have to stick out of it.
            hub_radius: hub_radius.min(0.6 * length),
        }
    }

    /// 0 without a hub.
    pub fn hub_radius(&self) -> f32 {
        self.hub_radius
    }

    /// Where the arms are after `time` simulated seconds.
    pub fn place(&self, time: f64, arms: &mut Vec<Arm>) {
        let [x, y] = Arena::STANDARD.center;
        let thickness = self.thickness;
        let from_center = |angle: f64, length: f32| {
            let (sin, cos) = angle.sin_cos();
            let end = [x + length * cos as f32, y + length * sin as f32];
            Arm {
                ends: [[x, y], end],
                thickness,
            }
        };
        arms.clear();
        match self.motion {
            Motion::Spin {
                count,
                speed,
                length,
            } => {
                let start = spin_angle(speed, time);
                arms.extend((0..count).map(|arm| {
                    from_center(start + TAU * f64::from(arm) / f64::from(count), length)
                }));
            }
            Motion::Scissors {
                length,
                angle,
                period,
            } => {
                let angle = f64::from(angle.at(phase(time, period)));
                arms.extend([1.0, -1.0].map(|side| from_center(TAU / 4.0 + side * angle, length)));
            }
            Motion::Press {
                half_length,
                drop,
                offset,
                period,
            } => {
                let y = y + drop;
                let offset = offset.at(phase(time, period));
                arms.extend([-offset, offset].map(|offset| Arm {
                    ends: [[x + offset, y - half_length], [x + offset, y + half_length]],
                    thickness,
                }));
            }
        }
    }

    /// The turning arms as one shape. Other motions have none, but may have a hub.
    pub fn blades(&self, time: f64) -> Blades {
        match self.motion {
            Motion::Spin {
                count,
                speed,
                length,
            } => Blades {
                count,
                angle: spin_angle(speed, time) as f32,
                length: length + self.thickness / 2.0,
                thickness: self.thickness,
                hub_radius: self.hub_radius,
            },
            Motion::Scissors { .. } | Motion::Press { .. } => Blades {
                hub_radius: self.hub_radius,
                ..Blades::default()
            },
        }
    }

    /// Number of the closing that is going on, counted from 0. `None` while the arms open or if
    /// they never close.
    pub fn closing(&self, time: f64) -> Option<u32> {
        match self.motion {
            Motion::Spin { .. } => None,
            Motion::Scissors { period, .. } | Motion::Press { period, .. } => {
                (phase(time, period) <= 0.5).then_some((time / period) as u32)
            }
        }
    }

    /// Whether a ball lies between the two arms, where no second ball fits beside it any more.
    pub fn is_narrow(&self, arms: &[Arm], center: [f32; 2]) -> bool {
        let &[first, second] = arms else {
            return false;
        };
        let clearance = self.thickness / 2.0 + self.ball_radius;
        let distances = [(first, second), (second, first)].map(|(arm, other)| {
            let (along, beside) = local(&arm, center);
            let [from, to] = other.ends;
            let middle = [0, 1].map(|axis| (from[axis] + to[axis]) / 2.0);
            let inside = beside * local(&arm, middle).1.signum();
            ((0.0..=1.0).contains(&along) && inside > 0.0).then_some(inside)
        });
        let [Some(first), Some(second)] = distances else {
            return false;
        };
        first + second - 2.0 * clearance < 2.0 * self.ball_radius
    }
}

/// Farthest that the arms of a press go from the center.
///
/// Balls can always pass the ends, as long as the press still moves by a ball diameter. Long arms
/// among big balls come closer to the circle instead.
fn widest_press(half_length: f32, half_thickness: f32, ball_radius: f32, closed: f32) -> f32 {
    /// Leaves room for the balls that are outside of the arms.
    const WIDEST: f32 = 0.5 * Arena::STANDARD.radius;
    let widest = |gap: f32| press_reach(gap, half_thickness, half_length);
    let least = (closed + 2.0 * ball_radius).min(widest(2.0));
    widest(PASSAGE * 2.0 * ball_radius).min(WIDEST).max(least)
}

/// How far an arm end can be from the center along one axis when it is this far along the other,
/// so that `gap` stays between it and the circle.
fn press_reach(gap: f32, half_thickness: f32, other_axis: f32) -> f32 {
    let reach = Arena::STANDARD.radius - gap - half_thickness;
    (reach * reach - other_axis * other_axis).max(0.0).sqrt()
}

fn spin_angle(speed: f64, time: f64) -> f64 {
    (speed * time).rem_euclid(TAU)
}

fn phase(time: f64, period: f64) -> f64 {
    (time / period).fract()
}

/// Position along the middle line as a share of its length, and distance beside it.
fn local(arm: &Arm, place: [f32; 2]) -> (f32, f32) {
    let [from, to] = arm.ends;
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let (x, y) = (place[0] - from[0], place[1] - from[1]);
    let squared = dx * dx + dy * dy;
    (
        (dx * x + dy * y) / squared,
        (dx * y - dy * x) / squared.sqrt(),
    )
}

/// Distance from the middle line.
pub(super) fn distance(arm: &Arm, place: [f32; 2]) -> f32 {
    let (along, _) = local(arm, place);
    let along = along.clamp(0.0, 1.0);
    let [from, to] = arm.ends;
    let [x, y] = [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * along - place[axis]);
    x.hypot(y)
}

/// Whether the straight way from `start` to `end` crosses the middle line.
pub(super) fn separates(arm: &Arm, start: [f32; 2], end: [f32; 2]) -> bool {
    let (start_along, start_beside) = local(arm, start);
    let (end_along, end_beside) = local(arm, end);
    if (start_beside < 0.0) == (end_beside < 0.0) {
        return false;
    }
    let share = start_beside / (start_beside - end_beside);
    let crossing = start_along + (end_along - start_along) * share;
    (0.0..=1.0).contains(&crossing)
}

#[cfg(test)]
mod tests {
    use sekans_config::limits;

    use super::*;

    const PERIOD: f32 = 2.0;

    fn config(motion: BladeMotion, ball: f32, thickness: f32, length: f32) -> BallMultiplierConfig {
        BallMultiplierConfig {
            blade_motion: motion,
            ball_radius: ball,
            blade_thickness: thickness,
            blade_length: length,
            squeeze_duration: PERIOD,
            ..BallMultiplierConfig::default()
        }
    }

    /// Every combination of the smallest, usual and largest sizes that is valid.
    fn all_sizes(motion: BladeMotion) -> impl Iterator<Item = BallMultiplierConfig> {
        [4.0, 9.0, 18.0, 40.0].into_iter().flat_map(move |ball| {
            [6.0, 16.0, 40.0].into_iter().flat_map(move |thickness| {
                let longest = limits::longest_blade(motion, ball);
                [60.0, 280.0, longest].map(|length| config(motion, ball, thickness, length))
            })
        })
    }

    fn at(arms: &Arms, time: f64) -> Vec<Arm> {
        let mut out = Vec::new();
        arms.place(time, &mut out);
        out
    }

    /// Distance between the middle lines at the ends that are farthest from the center.
    fn width(arms: &[Arm]) -> f32 {
        let [first, second] = [arms[0].ends[1], arms[1].ends[1]];
        (first[0] - second[0]).hypot(first[1] - second[1])
    }

    #[test]
    fn every_arm_stays_inside_of_the_circle() {
        let Arena { center, radius } = Arena::STANDARD;
        for motion in BladeMotion::ALL {
            for config in all_sizes(motion) {
                config_is_valid(&config);
                let arms = Arms::new(&config);
                for tick in 0..100 {
                    for arm in at(&arms, f64::from(tick) * 0.02) {
                        for end in arm.ends {
                            let distance = (end[0] - center[0]).hypot(end[1] - center[1]);
                            let outermost = distance + arm.thickness / 2.0;
                            assert!(outermost <= radius - 1.9, "{outermost} px, {config:?}");
                        }
                    }
                }
            }
        }
    }

    fn config_is_valid(game: &BallMultiplierConfig) {
        let mut config = sekans_config::ProjectConfig::default();
        let capacity = limits::ball_capacity(game.ball_radius).min(1000);
        config.mode = sekans_config::GameConfig::BallMultiplier(BallMultiplierConfig {
            goal: capacity,
            max_balls: capacity,
            ..game.clone()
        });
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn closed_arms_leave_a_bit_more_than_a_ball() {
        let closed = f64::from(PERIOD) / 2.0;
        for config in all_sizes(BladeMotion::Press) {
            let free = width(&at(&Arms::new(&config), closed)) - config.blade_thickness;
            let share = free / (2.0 * config.ball_radius);
            assert!((share - 1.2).abs() < 0.001, "{share}, {config:?}");
        }
        let config = config(BladeMotion::Scissors, 9.0, 16.0, 280.0);
        let free = width(&at(&Arms::new(&config), closed)) - 16.0;
        assert!((free / 18.0 - 1.2).abs() < 0.01, "{free}");
    }

    #[test]
    fn every_pair_of_arms_opens_visibly() {
        for motion in [BladeMotion::Scissors, BladeMotion::Press] {
            for config in all_sizes(motion) {
                let arms = Arms::new(&config);
                let open = width(&at(&arms, 0.0));
                let closed = width(&at(&arms, f64::from(PERIOD) / 2.0));
                // The end of the shortest arms is 40 px from the center.
                assert!(open - closed > 30.0, "{open} to {closed}, {config:?}");
            }
        }
    }

    #[test]
    fn squeezing_starts_and_ends_gently() {
        for motion in [BladeMotion::Scissors, BladeMotion::Press] {
            let arms = Arms::new(&config(motion, 9.0, 16.0, 280.0));
            let speed = |time: f64| {
                let [before, after] = [time - 0.005, time + 0.005].map(|t| width(&at(&arms, t)));
                (after - before) / 0.01
            };
            let half = f64::from(PERIOD) / 2.0;
            // Open and closed alternate, also in later rounds.
            for round in 1..4 {
                assert!(speed(f64::from(round) * half).abs() < 1.0);
            }
            assert!(speed(0.5 * half) < -200.0);
            assert!(speed(1.5 * half) > 200.0);
            assert_eq!(arms.closing(0.5 * half), Some(0));
            assert_eq!(arms.closing(1.5 * half), None);
            assert_eq!(arms.closing(2.5 * half), Some(1));
        }
    }

    #[test]
    fn turning_arms_are_the_same_as_the_blades() {
        let arms = Arms::new(&config(BladeMotion::Spin, 9.0, 16.0, 280.0));
        let [x, y] = Arena::STANDARD.center;
        for time in [0.0, 1.0, 100.0] {
            let blades = arms.blades(time);
            let placed = at(&arms, time);
            assert_eq!((blades.count, placed.len()), (6, 6));
            assert_eq!(blades.hub_radius, arms.hub_radius());
            for (arm, angle) in placed.iter().zip(blades.angles()) {
                assert_eq!((arm.ends[0], arm.thickness), ([x, y], blades.thickness));
                let length = blades.length - blades.thickness / 2.0;
                let end = [x + length * angle.cos(), y + length * angle.sin()];
                assert!((arm.ends[1][0] - end[0]).hypot(arm.ends[1][1] - end[1]) < 0.01);
            }
        }
        // 0.8 rad/s, clockwise on screen.
        assert!((arms.blades(1.0).angle - 0.8).abs() < 1e-6);
    }

    #[test]
    fn only_a_ball_between_closed_arms_has_a_narrow_place() {
        let arms = Arms::new(&config(BladeMotion::Press, 9.0, 16.0, 280.0));
        let closed = at(&arms, 1.0);
        let [x, _] = Arena::STANDARD.center;
        let y = (closed[0].ends[0][1] + closed[0].ends[1][1]) / 2.0;
        assert!(arms.is_narrow(&closed, [x, y]));
        assert!(arms.is_narrow(&closed, [x + 1.5, y + 100.0]));
        assert!(!arms.is_narrow(&closed, [x + 50.0, y]), "beside both");
        assert!(!arms.is_narrow(&closed, [x, y + 200.0]), "below");
        assert!(!arms.is_narrow(&at(&arms, 0.0), [x, y]), "open");

        let arms = Arms::new(&config(BladeMotion::Scissors, 9.0, 16.0, 280.0));
        let y = Arena::STANDARD.center[1];
        assert!(arms.is_narrow(&at(&arms, 1.0), [x, y + 250.0]));
        assert!(!arms.is_narrow(&at(&arms, 1.0), [x, y - 250.0]), "above");
        assert!(!arms.is_narrow(&at(&arms, 0.0), [x, y + 250.0]), "open");
    }

    #[test]
    fn crossing_the_middle_line_is_noticed() {
        let arm = Arm {
            ends: [[0.0, 0.0], [100.0, 0.0]],
            thickness: 10.0,
        };
        assert!(separates(&arm, [50.0, -20.0], [50.0, 20.0]));
        assert!(!separates(&arm, [50.0, 10.0], [50.0, 20.0]));
        assert!(!separates(&arm, [120.0, -20.0], [120.0, 20.0]));
        assert_eq!(distance(&arm, [50.0, 20.0]), 20.0);
        assert_eq!(distance(&arm, [130.0, 40.0]), 50.0);
    }
}
