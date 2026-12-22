use std::fmt;

use crate::Mouth;

/// Straight solid bar with round ends that moves on a given path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arm {
    /// Centers of the two round ends in video pixels. The arm reaches half of its thickness
    /// further.
    pub ends: [[f32; 2]; 2],
    /// Full width.
    pub thickness: f32,
}

/// How the arms move. Everything follows from the time alone, in simulated seconds.
pub trait Motion: fmt::Debug + Send + Sync {
    /// Replaces the content of `arms` with where the arms are. Always the same number in the same
    /// order. They move smoothly, stay in the circle and leave room for balls to pass their ends.
    fn place(&self, time: f64, arms: &mut Vec<Arm>);

    /// Spaces between two arms: the one that is closing and the one that is opening.
    fn mouths(&self, _time: f64) -> [Option<Mouth>; 2] {
        [None, None]
    }

    /// Radius of a solid disc in the middle of the circle, 0 for none.
    fn hub_radius(&self) -> f32 {
        0.0
    }

    /// Height in the video of a flat floor, below which the circle is solid.
    fn floor(&self) -> Option<f32> {
        None
    }

    /// Corners of a solid triangle that the arms only surround. `arms` come from
    /// [`place`](Self::place).
    fn filling(&self, _arms: &[Arm]) -> Option<[[f32; 2]; 3]> {
        None
    }

    /// Between which heights the first balls start, as shares of the radius of the circle above its
    /// center.
    fn start_heights(&self) -> [f32; 2] {
        [0.3, 0.9]
    }

    /// Appends what is drawn, from back to front. `arms` come from [`place`](Self::place) for the
    /// same time. Without an own version these are neon tubes and a hub.
    fn parts(&self, _time: f64, arms: &[Arm], parts: &mut Vec<Part>) {
        parts.extend(
            arms.iter()
                .map(|arm| Part::bar(arm.ends, arm.thickness, Material::Neon)),
        );
        if self.hub_radius() > 0.0 {
            parts.push(Part {
                shape: Shape::Disc {
                    center: crate::CENTER,
                    radius: self.hub_radius(),
                },
                material: Material::Hub,
                pressure: 0.0,
            });
        }
    }
}

/// Something to draw. The renderer knows materials, but no styles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub shape: Shape,
    pub material: Material,
    /// How far a press is closed: 0 is open, 1 means that it presses with all its force.
    pub pressure: f32,
}

/// In video pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Straight, with round ends around these centers.
    Bar {
        ends: [[f32; 2]; 2],
        thickness: f32,
    },
    Disc {
        center: [f32; 2],
        radius: f32,
    },
    Triangle([[f32; 2]; 3]),
    /// The part of the circle below this height.
    Below(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// Tube of an arm.
    Neon,
    /// Disc from which the arms start.
    Hub,
    /// Heavy body of a press. Its parts belong together.
    Steel,
    /// Hardened plate that touches the balls.
    Face,
    /// Polished rod. The balls pass in front of it.
    Piston,
    /// Housing of the piston. The balls pass in front of it.
    Cylinder,
    /// Solid base that never moves.
    Table,
}

impl Part {
    pub fn bar(ends: [[f32; 2]; 2], thickness: f32, material: Material) -> Self {
        Self {
            shape: Shape::Bar { ends, thickness },
            material,
            pressure: 0.0,
        }
    }
}
