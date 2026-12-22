use std::f64::consts::{PI, TAU};

use sekans_config::{BallMultiplierConfig, BladeMotion, PressDirection, limits};

use super::mouth::{Mouth, Shape};
use crate::physics::Arm;
use crate::{Arena, Blades};

/// Space between circle and arm ends that lets balls pass, in ball diameters.
const PASSAGE: f32 = 1.2;
/// Distance between the middle lines of closed arms, as a share of their thickness. Below 1 they
/// overlap a little, so that they look like one.
const CLOSED: f32 = 0.8;
/// The faces of a press are flat, so they only have to touch. This many pixels of overlap hide the
/// seam.
const PRESS_OVERLAP: f32 = 1.0;
/// How far the plate of an open press from the top is above the center, at most.
const HIGHEST_PLATE: f32 = 150.0;
/// Seconds that closed arms rest.
const REST: f64 = 0.1;

/// Shape and motion of the arms. Everything follows from the time alone.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Arms {
    motion: Motion,
    thickness: f32,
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
    /// Two arms that turn in opposite directions and meet at the bottom and at the top.
    Opposed {
        length: f32,
        /// Seconds from one meeting to the next.
        period: f64,
    },
    /// Two arms that hang from the center like an open pair of scissors.
    Scissors {
        length: f32,
        /// Angle between the vertical and each arm.
        angle: Swing,
        period: f64,
    },
    /// Two thick plates, of which one may be the table.
    Press {
        /// Direction in which they press, and direction of their middle lines.
        across: [f32; 2],
        lengthwise: [f32; 2],
        /// How far the middle of the plates is from the center, lengthwise.
        middle: f32,
        plates: [Plate; 2],
        /// The second plate never moves. It is not an arm but the flat top of the table.
        has_table: bool,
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
    /// Open at time 0, closed after half of the period.
    fn at(self, time: f64, period: f64) -> f32 {
        let rest = REST / period;
        let from_closed = (2.0 * phase(time, period) - 1.0).abs();
        let way = ((from_closed - rest) / (1.0 - rest)).max(0.0);
        let opening = 0.5 - 0.5 * (way * PI).cos();
        self.closed + (self.open - self.closed) * opening as f32
    }
}

/// A plate of a press.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plate {
    half_length: f32,
    /// Distance of its middle line from the center in the direction of the pressing, when the press
    /// is open and closed.
    open: f32,
    closed: f32,
}

impl Plate {
    fn at(self, closed_share: f32) -> f32 {
        self.open + (self.closed - self.open) * closed_share
    }
}

/// One round of a hydraulic press: it waits, comes closer at a steady speed, slows down where it
/// meets the balls and presses with force, rests while everything between it is crushed, and draws
/// back more slowly than it came.
struct Stroke;

impl Stroke {
    /// Shares of the period, and how fast the press closes there in whole ways per period. In
    /// between the speed changes evenly, so it never jumps. All of it adds up to one way there and
    /// one way back.
    const SPEEDS: [(f64, f64); 11] = [
        (0.0, 0.0),
        (0.06, 0.0),
        (0.10, Self::APPROACH),
        (0.28, Self::APPROACH),
        (0.34, Self::PRESSING),
        (0.45, Self::PRESSING),
        (Self::SHUT, 0.0),
        (Self::OPENS, 0.0),
        (0.64, -Self::RETREAT),
        (0.92, -Self::RETREAT),
        (1.0, 0.0),
    ];
    const APPROACH: f64 = 1.0 / (0.23 + 0.155 * 0.25);
    const PRESSING: f64 = 0.25 * Self::APPROACH;
    const RETREAT: f64 = 1.0 / 0.35;
    /// The press is closed from here on, as a share of the period.
    const SHUT: f64 = 0.48;
    /// It starts to open here.
    const OPENS: f64 = 0.58;

    /// 0 when open, 1 when closed.
    fn closed_share(time: f64, period: f64) -> f32 {
        let phase = phase(time, period);
        if (Self::SHUT..=Self::OPENS).contains(&phase) {
            return 1.0;
        }
        let mut way = 0.0;
        for pair in Self::SPEEDS.windows(2) {
            let [(start, from), (end, to)] = [pair[0], pair[1]];
            if phase <= start {
                break;
            }
            let passed = phase.min(end) - start;
            let speed = from + (to - from) * passed / (end - start);
            way += passed * (from + speed) / 2.0;
        }
        way.clamp(0.0, 1.0) as f32
    }
}

impl Arms {
    /// Needs a valid config.
    pub fn new(config: &BallMultiplierConfig) -> Self {
        let thickness = config.blade_thickness;
        let half = thickness / 2.0;
        let length = config.blade_length;
        // From the center to the middle of the round tip.
        let to_tip = length - half;
        let closed = CLOSED * half;
        let period = f64::from(config.squeeze_duration);
        let (motion, hub_radius) = match config.blade_motion {
            BladeMotion::Spin => (
                Motion::Spin {
                    count: config.blade_count,
                    speed: f64::from(config.blade_speed),
                    length: to_tip,
                },
                28.0 + half,
            ),
            BladeMotion::Opposed => (
                Motion::Opposed {
                    length: to_tip,
                    period,
                },
                10.0 + half,
            ),
            BladeMotion::Scissors => (
                Motion::Scissors {
                    length: to_tip,
                    angle: Swing {
                        open: 80f32.to_radians(),
                        closed: (closed / to_tip).asin(),
                    },
                    period,
                },
                10.0 + half,
            ),
            BladeMotion::Press => (press(config, half, period), 0.0),
        };
        Self {
            motion,
            thickness,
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
            Motion::Opposed { length, period } => {
                // The first one starts on the right and turns clockwise.
                let angle = PI * (turns(time, period) - 1.0);
                arms.extend([1.0, -1.0].map(|side| from_center(PI / 2.0 + side * angle, length)));
            }
            Motion::Scissors {
                length,
                angle,
                period,
            } => {
                let angle = f64::from(angle.at(time, period));
                arms.extend([1.0, -1.0].map(|side| from_center(PI / 2.0 + side * angle, length)));
            }
            Motion::Press {
                across,
                lengthwise,
                middle,
                plates,
                has_table,
                period,
            } => {
                let closed = Stroke::closed_share(time, period);
                let moving = if has_table { &plates[..1] } else { &plates };
                arms.extend(moving.iter().map(|plate| {
                    let line = plate.at(closed);
                    let ends = [-plate.half_length, plate.half_length].map(|end| {
                        [0, 1].map(|axis| {
                            Arena::STANDARD.center[axis]
                                + line * across[axis]
                                + (middle + end) * lengthwise[axis]
                        })
                    });
                    Arm { ends, thickness }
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
            _ => Blades {
                hub_radius: self.hub_radius,
                ..Blades::default()
            },
        }
    }

    /// How far a press is closed, from 0 to 1. `None` for other motions.
    pub fn press(&self, time: f64) -> Option<f32> {
        match self.motion {
            Motion::Press { period, .. } => Some(Stroke::closed_share(time, period)),
            _ => None,
        }
    }

    /// Between which heights the first balls start, as shares of the radius of the circle above its
    /// center.
    pub fn start_heights(&self) -> [f32; 2] {
        match self.motion {
            // Not on top of the plate.
            Motion::Press {
                has_table: true, ..
            } => [-0.4, 0.2],
            _ => [0.3, 0.9],
        }
    }

    /// Height in the video of the flat top of the table, if there is one.
    pub fn table(&self) -> Option<f32> {
        match self.motion {
            Motion::Press {
                has_table: true, ..
            } => Some(Arena::STANDARD.center[1] + limits::PRESS_TABLE),
            _ => None,
        }
    }

    /// Spaces between two arms: the one that is closing and the one that is opening.
    pub fn mouths(&self, time: f64) -> [Option<Mouth>; 2] {
        let mouth = |number, shape| Mouth {
            number,
            shape,
            thickness: self.thickness,
        };
        let down = [0.0, 1.0];
        match self.motion {
            Motion::Spin { .. } => [None, None],
            Motion::Opposed { length, period } => {
                let turns = turns(time, period);
                let last = turns.floor();
                [last + 1.0, last].map(|meeting| {
                    // The first meeting is at the bottom, the second at the top.
                    let is_down = meeting.rem_euclid(2.0) == 1.0;
                    let shape = Shape::Hinged {
                        direction: if is_down { down } else { [0.0, -1.0] },
                        half_angle: sin_cos(PI * (meeting - turns).abs()),
                        length,
                    };
                    // Nothing has met before the first meeting.
                    (meeting >= 1.0).then(|| mouth(meeting as u32, shape))
                })
            }
            Motion::Scissors {
                length,
                angle,
                period,
            } => {
                let shape = Shape::Hinged {
                    direction: down,
                    half_angle: sin_cos(f64::from(angle.at(time, period))),
                    length,
                };
                closing_or_opening(time, period, 0.5, |number| mouth(number, shape))
            }
            Motion::Press {
                across,
                lengthwise,
                middle,
                plates,
                has_table,
                period,
            } => {
                let closed = Stroke::closed_share(time, period);
                let lines = plates.map(|plate| plate.at(closed));
                let shape = Shape::Parallel {
                    across,
                    lengthwise,
                    middle,
                    half_length: plates[0].half_length,
                    lines,
                    meeting: if has_table {
                        lines[1] - self.thickness / 2.0
                    } else {
                        0.0
                    },
                };
                closing_or_opening(time, period, Stroke::OPENS, |number| mouth(number, shape))
            }
        }
    }
}

/// Plates with this half thickness.
fn press(config: &BallMultiplierConfig, half: f32, period: f64) -> Motion {
    let half_length = config.blade_length / 2.0 - half;
    let faces = half - PRESS_OVERLAP / 2.0;
    match config.press_direction {
        PressDirection::FromSides => {
            let open = widest_press(half_length, half, config.ball_radius);
            // Balls gather at the bottom, so that is where short plates are most useful.
            let lowest = press_reach(config.ball_radius, half, open);
            Motion::Press {
                across: [1.0, 0.0],
                lengthwise: [0.0, 1.0],
                middle: (lowest - half_length).max(0.0),
                plates: [-1.0, 1.0].map(|side| Plate {
                    half_length,
                    open: side * open,
                    closed: side * faces,
                }),
                has_table: false,
                period,
            }
        }
        PressDirection::FromTop => {
            let table = limits::PRESS_TABLE + half;
            let highest = press_reach(config.ball_radius, half, half_length).min(HIGHEST_PLATE);
            Motion::Press {
                across: [0.0, 1.0],
                lengthwise: [1.0, 0.0],
                middle: 0.0,
                plates: [
                    Plate {
                        half_length,
                        open: -highest,
                        closed: table - 2.0 * faces,
                    },
                    Plate {
                        half_length,
                        open: table,
                        closed: table,
                    },
                ],
                has_table: true,
                period,
            }
        }
    }
}

/// Farthest that the arms of a press go from the center. Balls can always pass the ends.
fn widest_press(half_length: f32, half_thickness: f32, ball_radius: f32) -> f32 {
    /// Leaves room for the balls that are outside of the arms.
    const WIDEST: f32 = 0.5 * Arena::STANDARD.radius;
    press_reach(ball_radius, half_thickness, half_length).min(WIDEST)
}

/// How far an arm end can be from the center along one axis when it is this far along the other,
/// so that balls still pass between it and the circle.
fn press_reach(ball_radius: f32, half_thickness: f32, other_axis: f32) -> f32 {
    let reach = Arena::STANDARD.radius - PASSAGE * 2.0 * ball_radius - half_thickness;
    (reach * reach - other_axis * other_axis).max(0.0).sqrt()
}

/// `opens` is the share of the period from which on the arms open.
fn closing_or_opening(
    time: f64,
    period: f64,
    opens: f64,
    mouth: impl Fn(u32) -> Mouth,
) -> [Option<Mouth>; 2] {
    let mouth = mouth((time / period) as u32 + 1);
    if phase(time, period) < opens {
        [Some(mouth), None]
    } else {
        [None, Some(mouth)]
    }
}

/// Half turns of opposed arms, which meet at every whole number. They start between two meetings
/// and slow down until they stand still for a moment at each.
fn turns(time: f64, period: f64) -> f64 {
    let turns = 0.5 + time / period;
    turns - (turns * TAU).sin() / TAU
}

fn sin_cos(angle: f64) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [sin as f32, cos as f32]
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
    use super::*;

    const PERIOD: f32 = 2.0;

    /// Every way in which the arms can move.
    const MOTIONS: [(BladeMotion, PressDirection); 5] = [
        (BladeMotion::Spin, PressDirection::FromTop),
        (BladeMotion::Opposed, PressDirection::FromTop),
        (BladeMotion::Scissors, PressDirection::FromTop),
        (BladeMotion::Press, PressDirection::FromTop),
        (BladeMotion::Press, PressDirection::FromSides),
    ];

    /// With the usual sizes.
    fn config(motion: (BladeMotion, PressDirection)) -> BallMultiplierConfig {
        let mut config = BallMultiplierConfig {
            blade_motion: motion.0,
            press_direction: motion.1,
            squeeze_duration: PERIOD,
            ..BallMultiplierConfig::default()
        };
        config.blade_length = config.default_blade_length();
        config.blade_thickness = config.default_blade_thickness();
        config
    }

    /// Every combination of the smallest, usual and largest sizes that is valid.
    fn all_sizes(
        motion: (BladeMotion, PressDirection),
    ) -> impl Iterator<Item = BallMultiplierConfig> {
        let usual = config(motion);
        [2.0, 9.0, 18.0, 40.0].into_iter().flat_map(move |radius| {
            let sized = BallMultiplierConfig {
                ball_radius: radius,
                ..usual.clone()
            };
            [6.0, 16.0, sized.thickest_blade()]
                .into_iter()
                .flat_map(move |blade_thickness| {
                    [60.0, 280.0, sized.longest_blade()].map(|blade_length| BallMultiplierConfig {
                        blade_length,
                        blade_thickness,
                        ..sized.clone()
                    })
                })
        })
    }

    fn at(arms: &Arms, time: f64) -> Vec<Arm> {
        let mut out = Vec::new();
        arms.place(time, &mut out);
        out
    }

    /// The narrower space between the arms, whether they close or open.
    fn mouth(arms: &Arms, time: f64) -> Mouth {
        let mouths = arms.mouths(time).into_iter().flatten();
        mouths
            .min_by(|a, b| a.width(100.0).total_cmp(&b.width(100.0)))
            .expect("two arms have a mouth")
    }

    /// First second at which the arms are closed.
    fn closed_at(motion: BladeMotion) -> f64 {
        match motion {
            BladeMotion::Press => Stroke::SHUT * f64::from(PERIOD),
            _ => 0.5 * f64::from(PERIOD),
        }
    }

    #[test]
    fn every_arm_stays_inside_of_the_circle_and_above_the_table() {
        let Arena { center, radius } = Arena::STANDARD;
        for motion in MOTIONS {
            for config in all_sizes(motion) {
                let arms = Arms::new(&config);
                for tick in 0..100 {
                    for arm in at(&arms, f64::from(tick) * 0.02) {
                        for end in arm.ends {
                            let distance = (end[0] - center[0]).hypot(end[1] - center[1]);
                            let outermost = distance + arm.thickness / 2.0;
                            assert!(outermost <= radius - 1.9, "{outermost} px, {config:?}");
                            if let Some(table) = arms.table() {
                                // The faces overlap by one pixel to hide the seam.
                                assert!(end[1] + arm.thickness / 2.0 <= table + 1.01);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn closed_arms_touch_everywhere() {
        for motion in &MOTIONS[1..] {
            for config in all_sizes(*motion) {
                let arms = Arms::new(&config);
                let mouth = mouth(&arms, closed_at(motion.0));
                for share in [0.0, 0.25, 0.5] {
                    let width = mouth.width(share * config.blade_length);
                    // Not far into each other, or a plate would seem to become thinner.
                    assert!(width <= 0.0, "{width} px are open, {config:?}");
                    if motion.0 == BladeMotion::Press {
                        assert!(width >= -1.01, "{width}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_pair_of_arms_opens_far_enough_for_a_ball() {
        for motion in &MOTIONS[1..] {
            for config in all_sizes(*motion) {
                let arms = Arms::new(&config);
                let width = mouth(&arms, 0.0).width(config.blade_length / 2.0);
                // The end of the shortest arms is 40 px from the center.
                let least = (2.0 * config.ball_radius).min(18.0);
                assert!(width > least, "{width}, {config:?}");
            }
        }
    }

    #[test]
    fn no_arm_ever_jumps_or_changes_its_speed_suddenly() {
        const DT: f64 = 1.0 / 960.0;
        for motion in MOTIONS {
            let arms = Arms::new(&config(motion));
            let speeds: Vec<[f32; 2]> = (0..5000)
                .map(|tick| {
                    let time = f64::from(tick) * DT;
                    let (before, after) = (at(&arms, time), at(&arms, time + DT));
                    let way = |axis: usize| after[0].ends[1][axis] - before[0].ends[1][axis];
                    [way(0), way(1)].map(|way| way / DT as f32)
                })
                .collect();
            for pair in speeds.windows(2) {
                let change = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
                assert!(change < 25.0, "{change} px/s in one step, {motion:?}");
            }
        }
    }

    #[test]
    fn a_press_works_like_a_hydraulic_one() {
        let period = 3.0;
        let closed = |share: f64| Stroke::closed_share(share * period, period);
        let speed = |share: f64| (closed(share + 0.005) - closed(share - 0.005)) / 0.01;
        // It waits, comes at a steady speed, presses slowly, rests, and goes back.
        assert_eq!((closed(0.0), closed(0.05)), (0.0, 0.0));
        let approach = speed(0.12);
        assert!((speed(0.26) - approach).abs() < 0.01, "steady");
        let pressing = speed(0.40);
        assert!(pressing > 0.1 && pressing < 0.4 * approach, "{pressing}");
        assert!((0.05..0.3).contains(&(1.0 - closed(0.34))), "{pressing}");
        assert!([0.48, 0.5, 0.58].iter().all(|&share| closed(share) == 1.0));
        let back = -speed(0.8);
        assert!(back > 1.0 && back < 0.9 * approach, "{back}, {approach}");
        // All of it takes exactly one period.
        assert!(closed(0.9999) < 1e-3);
        assert_eq!(closed(1.02), 0.0);
        assert_eq!(closed(7.5), 1.0);
        // The speeds add up to the whole way without any correction.
        assert!((closed(0.4799) - 1.0).abs() < 1e-3);
        assert!((closed(0.5801) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn only_a_press_tells_how_far_it_is_closed() {
        for motion in MOTIONS {
            let arms = Arms::new(&config(motion));
            let is_press = motion.0 == BladeMotion::Press;
            let has_table = is_press && motion.1 == PressDirection::FromTop;
            assert_eq!(arms.press(1.0), is_press.then_some(1.0));
            assert_eq!(arms.table(), has_table.then_some(1100.0));
            assert_eq!(arms.hub_radius() > 0.0, !is_press);
            // The table is not an arm.
            let count = match motion.0 {
                BladeMotion::Spin => 6,
                _ if has_table => 1,
                _ => 2,
            };
            assert_eq!(at(&arms, 0.3).len(), count);
        }
    }

    #[test]
    fn meetings_are_counted() {
        for motion in &MOTIONS[1..] {
            let arms = Arms::new(&config(*motion));
            let numbers = |time| arms.mouths(time).map(|mouth| mouth.map(|m| m.number));
            assert_eq!(numbers(0.5), [Some(1), None], "{motion:?}");
            let [_, opening] = numbers(1.5);
            assert_eq!(opening, Some(1));
            assert_eq!(numbers(2.5)[0], Some(2));
            assert_eq!(numbers(3.5)[1], Some(2));
        }
        // Opposed arms already close again while they open on the other side.
        let arms = Arms::new(&config(MOTIONS[1]));
        assert_eq!(arms.mouths(1.5)[0].map(|mouth| mouth.number), Some(2));
        assert_eq!(Arms::new(&config(MOTIONS[0])).mouths(1.0), [None, None]);
    }

    #[test]
    fn a_ball_is_only_between_the_arms_if_they_can_press_it() {
        let [x, y] = Arena::STANDARD.center;
        let finds = |motion: usize, place| {
            let mouth = mouth(&Arms::new(&config(MOTIONS[motion])), 0.6);
            mouth
                .locate(place)
                .is_some_and(|spot| !spot.beyond && spot.width > 0.0)
        };
        for hinged in [1, 2] {
            assert!(finds(hinged, [x, y + 250.0]));
            assert!(!finds(hinged, [x, y - 250.0]), "above");
            assert!(!finds(hinged, [x, y + 380.0]), "beyond the tips");
        }
        let (top, sides) = (3, 4);
        assert!(finds(top, [x + 200.0, y + 290.0]));
        assert!(!finds(top, [x + 200.0, y - 200.0]), "on the plate");
        assert!(!finds(top, [x + 255.0, y + 290.0]), "beside the plate");
        assert!(finds(sides, [x, y - 300.0]));
        assert!(!finds(sides, [x + 200.0, y]), "outside");
        assert!(!finds(sides, [x, y + 380.0]), "below the plates");
    }

    #[test]
    fn turning_arms_are_the_same_as_the_blades() {
        let arms = Arms::new(&config(MOTIONS[0]));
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
