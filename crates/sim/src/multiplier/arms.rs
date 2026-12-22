use std::f64::consts::{PI, TAU};

use sekans_config::{BallMultiplierConfig, BladeMotion};

use super::mouth::{Mouth, Shape};
use crate::physics::Arm;
use crate::{Arena, Blades};

/// Space between circle and arm ends that lets balls pass, in ball diameters.
const PASSAGE: f32 = 1.2;
/// Distance between the middle lines of closed arms, as a share of their thickness. Below 1 they
/// overlap a little, so that they look like one.
const CLOSED: f32 = 0.8;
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
    /// Open at time 0, closed after half of the period.
    fn at(self, time: f64, period: f64) -> f32 {
        let rest = REST / period;
        let from_closed = (2.0 * phase(time, period) - 1.0).abs();
        let way = ((from_closed - rest) / (1.0 - rest)).max(0.0);
        let opening = 0.5 - 0.5 * (way * PI).cos();
        self.closed + (self.open - self.closed) * opening as f32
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
            BladeMotion::Press => {
                let half_length = length / 2.0 - half;
                let open = widest_press(half_length, half, config.ball_radius);
                // Balls gather at the bottom, so that is where short arms are most useful.
                let lowest = press_reach(config.ball_radius, half, open);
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
                half_length,
                drop,
                offset,
                period,
            } => {
                let y = y + drop;
                let offset = offset.at(time, period);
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
            _ => Blades {
                hub_radius: self.hub_radius,
                ..Blades::default()
            },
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
                closing_or_opening(time, period, |number| mouth(number, shape))
            }
            Motion::Press {
                half_length,
                drop,
                offset,
                period,
            } => {
                let shape = Shape::Parallel {
                    middle: Arena::STANDARD.center[1] + drop,
                    half_length,
                    offset: offset.at(time, period),
                };
                closing_or_opening(time, period, |number| mouth(number, shape))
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

fn closing_or_opening(time: f64, period: f64, mouth: impl Fn(u32) -> Mouth) -> [Option<Mouth>; 2] {
    let mouth = mouth((time / period) as u32 + 1);
    if phase(time, period) < 0.5 {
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
