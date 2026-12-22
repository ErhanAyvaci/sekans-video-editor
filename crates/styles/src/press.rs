//! "Pres": a hydraulic press with thick plates.

use std::f64::consts::PI;

use crate::common::{
    BALL_RADIUS, CENTER, CIRCLE, PASSAGE, RADIUS, closing_or_opening, duration, most_for_passing,
    phase, round_length, thickness, tip_gap,
};
use crate::{
    Arm, Choice, Kind, Material, Motion, Mouth, MouthShape, Part, Setting, Shape, Situation, Style,
    Value,
};

/// How far the flat top of the table is below the center of the circle, in pixels. From there on
/// down the circle is solid. Higher up, 1000 balls would not fit.
const TABLE: f32 = 300.0;
/// The faces are flat, so they only have to touch. This many pixels of overlap hide the seam.
const OVERLAP: f32 = 1.0;
/// How far the plate of an open press from the top is above the center, at most.
const HIGHEST_PLATE: f32 = 150.0;
/// How steep the roof is on which balls glide off the plate of a press from the top: its height
/// compared to its width on each side. Too flat, and most of the balls ride up and down on the plate
/// instead of lying on the table below.
const ROOF_SLOPE: f32 = 1.125;
/// Distance of each open plate from the sides that even the longest ones reach, in pixels.
const LEAST_OPENING: f64 = 130.0;
const THICKEST: f32 = 60.0;

const FROM_TOP: &str = "from_top";
const FROM_SIDES: &str = "from_sides";

pub(crate) static STYLE: Style = Style {
    id: "press",
    name: "Pres",
    description: "Kalın pres başlıkları kapanıp topları ezer; arada sıkışan toptan 2 yeni top \
                  doğar.",
    settings: &[
        Setting {
            lively: &[Value::Choice(FROM_TOP), Value::Choice(FROM_SIDES)],
            ..Setting::new(
                "direction",
                "Pres yönü",
                "Pres başlıklarının nereden geldiği.",
                Kind::Choice(&[
                    Choice {
                        id: FROM_TOP,
                        name: "Yukarıdan",
                        description: "Üstten inen başlık alttaki sabit tablaya basar.",
                    },
                    Choice {
                        id: FROM_SIDES,
                        name: "Yandan",
                        description: "Sağdan ve soldan gelen iki başlık ortada birleşir.",
                    },
                ]),
                |_| Value::Choice(FROM_TOP),
            )
        },
        Setting {
            follows: &["direction"],
            ..duration(|situation| Value::Number(if has_table(situation) { 3.5 } else { 2.5 }))
        },
        Setting {
            most: Some(|situation| most_for_passing(situation, longest(situation))),
            follows: &[BALL_RADIUS, "direction"],
            ..Setting::new(
                "length",
                "Kol uzunluğu",
                "Başlıkların bir ucundan öbür ucuna boyu; yanından top geçebilsin diye en uzun \
                 hâli top boyutuna bağlıdır.",
                Kind::Number(60.0..=742.0, "px"),
                |situation| {
                    let longest = longest(situation);
                    Value::Number(round_length(if has_table(situation) {
                        // Narrow enough for the balls on top of the plate to get down to the table.
                        0.85 * longest
                    } else {
                        longest
                    }))
                },
            )
        },
        Setting {
            kind: Kind::Number(6.0..=THICKEST, "px"),
            default: |_| Value::Number(44.0),
            lively: &[
                Value::Number(36.0),
                Value::Number(40.0),
                Value::Number(44.0),
                Value::Number(48.0),
                Value::Number(52.0),
            ],
            ..thickness()
        },
    ],
    squeezes: true,
    ball_cooldown: 2.0,
    covered: |situation| {
        if !has_table(situation) {
            // Two bars with round ends.
            let [length, thickness] =
                ["length", "thickness"].map(|id| f64::from(situation.number(id)));
            let corners = (1.0 - PI / 4.0) * thickness * thickness;
            return 2.0 * (length * thickness - corners) / CIRCLE;
        }
        // Not the plate: it hides at least as many balls under it as it takes room from.
        let (radius, depth) = (f64::from(RADIUS), f64::from(TABLE));
        (radius * radius * (depth / radius).acos() - depth * half_table()) / CIRCLE
    },
    motion: |situation| Box::new(Press::new(situation)),
};

fn has_table(situation: &Situation) -> bool {
    situation.choice("direction") == FROM_TOP
}

/// Half of the width of the table.
fn half_table() -> f64 {
    let (radius, depth) = (f64::from(RADIUS), f64::from(TABLE));
    (radius * radius - depth * depth).sqrt()
}

fn longest(situation: &Situation) -> f32 {
    let gap = tip_gap(situation);
    // Whole pixels, because nobody needs the rest.
    if has_table(situation) {
        // The circle is narrowest where the plate meets the table.
        return (2.0 * (half_table() - gap)).floor() as f32;
    }
    // Upright and beside the center, so the ends come close to the circle when it is open.
    let half_thickness = f64::from(THICKEST) / 2.0;
    let reach = f64::from(RADIUS) - gap - half_thickness;
    let half = (reach * reach - LEAST_OPENING * LEAST_OPENING).sqrt();
    (2.0 * (half + half_thickness)).floor() as f32
}

#[derive(Debug)]
struct Press {
    /// Direction in which the plates press, and direction of their middle lines.
    across: [f32; 2],
    lengthwise: [f32; 2],
    /// How far the middle of the plates is from the center, lengthwise.
    middle: f32,
    /// To the middle of the round ends.
    half_length: f32,
    thickness: f32,
    plates: [Plate; 2],
    /// Set for a press from the top: how far the tip of the roof on the first plate is above its
    /// middle line. The second plate never moves then. It is not an arm but the flat top of the
    /// table.
    roof: Option<f32>,
    stroke: Stroke,
    period: f64,
}

/// A plate of a press.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plate {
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

impl Press {
    fn new(situation: &Situation) -> Self {
        let ball_radius = situation.ball_radius;
        let thickness = situation.number("thickness");
        let period = f64::from(situation.number("duration"));
        let half = thickness / 2.0;
        let half_length = situation.number("length") / 2.0 - half;
        let faces = half - OVERLAP / 2.0;
        if !has_table(situation) {
            /// Leaves room for the balls that are outside of the plates.
            const WIDEST: f32 = 0.5 * RADIUS;
            let open = reach(ball_radius, half, half_length).min(WIDEST);
            // Balls gather at the bottom, so that is where short plates are most useful.
            let lowest = reach(ball_radius, half, open);
            return Self {
                across: [1.0, 0.0],
                lengthwise: [0.0, 1.0],
                middle: (lowest - half_length).max(0.0),
                half_length,
                thickness,
                plates: [-1.0, 1.0].map(|side| Plate {
                    open: side * open,
                    closed: side * faces,
                }),
                roof: None,
                stroke: Stroke::SIDES,
                period,
            };
        }
        let table = TABLE + half;
        let highest = reach(ball_radius, half, half_length).min(HIGHEST_PLATE);
        // Balls have to pass between its tip and the circle.
        let highest_tip = reach(ball_radius, half, 0.0);
        Self {
            across: [0.0, 1.0],
            lengthwise: [1.0, 0.0],
            middle: 0.0,
            half_length,
            thickness,
            plates: [
                Plate {
                    open: -highest,
                    closed: table - 2.0 * faces,
                },
                Plate {
                    open: table,
                    closed: table,
                },
            ],
            roof: Some((ROOF_SLOPE * half_length).min(highest_tip - highest)),
            stroke: Stroke::TOP,
            period,
        }
    }

    /// Place in the video.
    fn point(&self, line: f32, along: f32) -> [f32; 2] {
        [0, 1].map(|axis| {
            CENTER[axis] + line * self.across[axis] + (self.middle + along) * self.lengthwise[axis]
        })
    }
}

impl Motion for Press {
    fn place(&self, time: f64, arms: &mut Vec<Arm>) {
        let closed = self.stroke.closed_share(time, self.period);
        let moving = if self.roof.is_some() { 1 } else { 2 };
        let thickness = self.thickness;
        arms.clear();
        arms.extend(self.plates[..moving].iter().map(|plate| Arm {
            ends:
                [-self.half_length, self.half_length].map(|end| self.point(plate.at(closed), end)),
            thickness,
        }));
        if let Some(height) = self.roof {
            let [left, right] = arms[0].ends;
            let tip = [CENTER[0], left[1] - height];
            arms.extend([left, right].map(|end| Arm {
                ends: [end, tip],
                thickness,
            }));
        }
    }

    fn mouths(&self, time: f64) -> [Option<Mouth>; 2] {
        let closed = self.stroke.closed_share(time, self.period);
        let lines = self.plates.map(|plate| plate.at(closed));
        let shape = MouthShape::Parallel {
            across: self.across,
            lengthwise: self.lengthwise,
            middle: self.middle,
            half_length: self.half_length,
            lines,
            meeting: if self.roof.is_some() {
                lines[1] - self.thickness / 2.0
            } else {
                0.0
            },
        };
        closing_or_opening(time, self.period, self.stroke.opens, |number| Mouth {
            number,
            shape,
            thickness: self.thickness,
        })
    }

    fn floor(&self) -> Option<f32> {
        self.roof.map(|_| CENTER[1] + TABLE)
    }

    fn filling(&self, arms: &[Arm]) -> Option<[[f32; 2]; 3]> {
        self.roof?;
        let [plate, slope, ..] = arms else {
            return None;
        };
        Some([plate.ends[0], plate.ends[1], slope.ends[1]])
    }

    fn start_heights(&self) -> [f32; 2] {
        if self.roof.is_some() {
            // Not on top of the plate.
            [-0.4, 0.2]
        } else {
            [0.3, 0.9]
        }
    }

    fn parts(&self, time: f64, arms: &[Arm], parts: &mut Vec<Part>) {
        /// Pixels.
        const FACE: f32 = 6.0;
        let pressure = self.stroke.closed_share(time, self.period);
        let half = self.thickness / 2.0;
        let (piston, cylinder) = (0.7 * self.thickness, 1.3 * self.thickness);
        let back = half + self.roof.unwrap_or(0.0);
        let wall = (RADIUS * RADIUS - self.middle * self.middle).sqrt();
        let moving = if self.roof.is_some() { 1 } else { 2 };
        if let Some(floor) = self.floor() {
            parts.push(Part {
                shape: Shape::Below(floor),
                material: Material::Table,
                pressure,
            });
        }
        for plate in &self.plates[..moving] {
            let outwards = plate.open.signum();
            // Ends behind the open plate, so that it is never in the way.
            let end = (plate.open.abs() + back + cylinder / 2.0).min(wall);
            let line = plate.at(pressure);
            let from_wall = |to: f32| [outwards * wall, to].map(|line| self.point(line, 0.0));
            let rod = from_wall(line + outwards * self.roof.unwrap_or(0.0));
            parts.push(Part::bar(rod, piston, Material::Piston));
            parts.push(Part::bar(
                from_wall(outwards * end),
                cylinder,
                Material::Cylinder,
            ));
        }
        let steel = arms.iter().map(|arm| Shape::Bar {
            ends: arm.ends,
            thickness: arm.thickness,
        });
        parts.extend(
            self.filling(arms)
                .map(Shape::Triangle)
                .into_iter()
                .chain(steel)
                .map(|shape| Part {
                    shape,
                    material: Material::Steel,
                    pressure,
                }),
        );
        for plate in &self.plates[..moving] {
            let line = plate.at(pressure) - plate.open.signum() * (half - FACE / 2.0);
            let ends = [-self.half_length, self.half_length].map(|end| self.point(line, end));
            parts.push(Part {
                pressure,
                ..Part::bar(ends, FACE, Material::Face)
            });
        }
    }
}

/// How far an arm end can be from the center along one axis when it is this far along the other,
/// so that balls still pass between it and the circle.
fn reach(ball_radius: f32, half_thickness: f32, other_axis: f32) -> f32 {
    let reach = RADIUS - PASSAGE * 2.0 * ball_radius - half_thickness;
    (reach * reach - other_axis * other_axis).max(0.0).sqrt()
}

/// One round of a hydraulic press: it waits, comes closer at a steady speed, slows down where it
/// meets the balls and presses with force, rests while everything between it is crushed, and draws
/// back more slowly than it came.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stroke {
    /// Shares of the period, and how fast the press closes there in whole ways per period. In
    /// between the speed changes evenly, so it never jumps. All of it adds up to one way there and
    /// one way back.
    speeds: [(f64, f64); 11],
    /// The press is closed from here on, as a share of the period.
    shut: f64,
    /// It starts to open here.
    opens: f64,
}

impl Stroke {
    /// The plate from the top takes more time to go back and waits for longer, so that the balls on
    /// its roof get down to the table.
    const TOP: Self = Self {
        speeds: [
            (0.0, 0.0),
            (0.12, 0.0),
            (0.16, Self::TOP_APPROACH),
            (0.29, Self::TOP_APPROACH),
            (0.34, Self::TOP_PRESSING),
            (0.41, Self::TOP_PRESSING),
            (0.44, 0.0),
            (0.50, 0.0),
            (0.56, -Self::TOP_RETREAT),
            (0.88, -Self::TOP_RETREAT),
            (1.0, 0.0),
        ],
        shut: 0.44,
        opens: 0.50,
    };
    const TOP_APPROACH: f64 = 1.0 / (0.175 + 0.11 * 0.25);
    const TOP_PRESSING: f64 = 0.25 * Self::TOP_APPROACH;
    const TOP_RETREAT: f64 = 1.0 / 0.41;
    const SIDES: Self = Self {
        speeds: [
            (0.0, 0.0),
            (0.06, 0.0),
            (0.10, Self::APPROACH),
            (0.28, Self::APPROACH),
            (0.34, Self::PRESSING),
            (0.45, Self::PRESSING),
            (0.48, 0.0),
            (0.58, 0.0),
            (0.64, -Self::RETREAT),
            (0.92, -Self::RETREAT),
            (1.0, 0.0),
        ],
        shut: 0.48,
        opens: 0.58,
    };
    const APPROACH: f64 = 1.0 / (0.23 + 0.155 * 0.25);
    const PRESSING: f64 = 0.25 * Self::APPROACH;
    const RETREAT: f64 = 1.0 / 0.35;

    /// 0 when open, 1 when closed.
    fn closed_share(&self, time: f64, period: f64) -> f32 {
        let phase = phase(time, period);
        if (self.shut..=self.opens).contains(&phase) {
            return 1.0;
        }
        let mut way = 0.0;
        for pair in self.speeds.windows(2) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ArmConfig;

    fn press(direction: &'static str) -> ArmConfig {
        let mut arms = ArmConfig::new(&STYLE, 9.0);
        arms.change("direction", direction, 9.0);
        arms
    }

    #[test]
    fn the_start_values_fit_the_direction() {
        for (direction, usual, longest) in [(FROM_TOP, 400.0, 485.0), (FROM_SIDES, 690.0, 706.0)] {
            let arms = press(direction);
            assert_eq!(arms.number("length"), usual);
            assert_eq!(arms.most(&STYLE.settings[2], 9.0).unwrap().value, longest);
        }
        // The table covers 7.2 % of the circle.
        assert!((press(FROM_TOP).covered(9.0) - 0.0721).abs() < 1e-3);
        // Two plates of 690 x 44 px.
        assert!((press(FROM_SIDES).covered(9.0) - 0.1191).abs() < 1e-3);
    }

    #[test]
    fn it_works_like_a_hydraulic_one() {
        let period = 2.0;
        for stroke in [Stroke::TOP, Stroke::SIDES] {
            let closed = |share: f64| stroke.closed_share(share * period, period);
            let speed = |share: f64| (closed(share + 0.005) - closed(share - 0.005)) / 0.01;
            // It waits, comes at a steady speed, presses slowly, rests, and goes back.
            assert_eq!((closed(0.0), closed(0.05)), (0.0, 0.0));
            let approach = speed(0.17);
            assert!((speed(0.27) - approach).abs() < 0.01, "steady");
            let pressing = speed(0.38);
            assert!(pressing > 0.1 && pressing < 0.4 * approach, "{pressing}");
            assert!((0.05..0.3).contains(&(1.0 - closed(0.34))));
            let rest = [
                stroke.shut,
                (stroke.shut + stroke.opens) / 2.0,
                stroke.opens,
            ];
            assert!(rest.iter().all(|&share| closed(share) == 1.0));
            let back = -speed(0.8);
            assert!(back > 1.0 && back < 0.9 * approach, "{back}, {approach}");
            // All of it takes exactly one period.
            assert!(closed(0.9999) < 1e-3);
            assert_eq!(closed(1.02), 0.0);
            assert_eq!(closed(7.5), 1.0);
            // The speeds add up to the whole way without any correction.
            assert!((closed(stroke.shut - 1e-4) - 1.0).abs() < 1e-3);
            assert!((closed(stroke.opens + 1e-4) - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn closed_faces_touch_but_do_not_run_into_each_other() {
        for direction in [FROM_TOP, FROM_SIDES] {
            let [closing, _] = press(direction).motion(9.0).mouths(1.21);
            let width = closing.unwrap().width(100.0);
            assert!((-1.01..=-0.99).contains(&width), "{width}");
        }
    }

    #[test]
    fn only_the_press_from_the_top_has_a_table_and_a_roof() {
        let place = |direction| {
            let motion = press(direction).motion(9.0);
            let mut arms = Vec::new();
            motion.place(0.0, &mut arms);
            let filling = motion.filling(&arms);
            (motion.floor(), arms, filling)
        };
        let (floor, arms, filling) = place(FROM_TOP);
        assert_eq!((floor, arms.len()), (Some(1100.0), 3));
        let [left, right, tip] = filling.unwrap();
        assert_eq!([left, right], arms[0].ends);
        // At least as steep as 45 degrees, and right in the middle.
        assert_eq!(tip[0], 540.0);
        assert!(left[1] - tip[1] >= right[0] - 540.0);
        // One ball fits between the tip and the circle.
        assert!(tip[1] - 22.0 - 400.0 >= 1.2 * 18.0);
        let (floor, arms, filling) = place(FROM_SIDES);
        assert_eq!((floor, arms.len(), filling), (None, 2, None));
    }

    #[test]
    fn a_ball_is_only_between_the_plates_if_they_can_press_it() {
        let [x, y] = CENTER;
        let finds = |direction, place| {
            let [closing, _] = press(direction).motion(9.0).mouths(0.6);
            let spot = closing.unwrap().locate(place);
            spot.is_some_and(|spot| !spot.beyond && spot.width > 0.0)
        };
        assert!(finds(FROM_TOP, [x + 170.0, y + 290.0]));
        assert!(!finds(FROM_TOP, [x + 170.0, y - 200.0]), "on the plate");
        assert!(!finds(FROM_TOP, [x + 220.0, y + 290.0]), "beside the plate");
        assert!(finds(FROM_SIDES, [x, y - 300.0]));
        assert!(!finds(FROM_SIDES, [x + 200.0, y]), "outside");
        assert!(!finds(FROM_SIDES, [x, y + 380.0]), "below the plates");
    }

    #[test]
    fn the_piston_follows_the_plate() {
        for direction in [FROM_TOP, FROM_SIDES] {
            let motion = press(direction).motion(9.0);
            let mut arms = Vec::new();
            // Open and closed.
            let lengths = [0.0, 0.97].map(|time| {
                motion.place(time, &mut arms);
                let mut parts = Vec::new();
                motion.parts(time, &arms, &mut parts);
                let faces = parts.iter().filter(|part| part.material == Material::Face);
                assert_eq!(faces.count(), if direction == FROM_TOP { 1 } else { 2 });
                let piston = parts.iter().find(|part| part.material == Material::Piston);
                let Some(Shape::Bar { ends: [a, b], .. }) = piston.map(|part| part.shape) else {
                    panic!("no piston");
                };
                (b[0] - a[0]).hypot(b[1] - a[1])
            });
            assert!(lengths[1] > lengths[0] + 100.0, "{lengths:?}");
        }
    }
}
