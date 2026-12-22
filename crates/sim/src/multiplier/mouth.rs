use crate::Arena;

/// Space between two arms that meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mouth {
    /// Counts the meetings, starting at 1.
    pub number: u32,
    pub shape: Shape,
    /// Of each arm.
    pub thickness: f32,
}

/// Lengths and angles go to the middle lines of the arms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shape {
    /// Both arms start at the center of the circle.
    Hinged {
        /// Where they meet, as a vector of length 1.
        direction: [f32; 2],
        /// Sine and cosine of the angle between `direction` and each arm, which goes from 0 to pi.
        half_angle: [f32; 2],
        length: f32,
    },
    /// Both arms are upright.
    Parallel {
        /// Vertical place of their middle.
        middle: f32,
        half_length: f32,
        /// Horizontal distance of each from the center of the circle.
        offset: f32,
    },
}

/// Where a ball is in a mouth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Spot {
    /// Distance from the hinge, or from the middle of the arms.
    pub along: f32,
    /// Free space across the mouth at this place. Negative if the arms overlap.
    pub width: f32,
    /// Farther out than the ends of the arms.
    pub beyond: bool,
}

impl Mouth {
    /// Direction in which the arms press. They always meet on a vertical line.
    pub const ACROSS: f32 = 0.0;

    /// `None` outside of the mouth. It goes on beyond the ends of the arms, up to the circle.
    pub fn locate(&self, place: [f32; 2]) -> Option<Spot> {
        let [x, y] = [0, 1].map(|axis| place[axis] - Arena::STANDARD.center[axis]);
        let (along, beyond) = match self.shape {
            Shape::Hinged {
                direction: [dx, dy],
                half_angle,
                length,
            } => {
                let along = x.hypot(y);
                let is_inside = dx * x + dy * y >= along * half_angle[1];
                (is_inside.then_some(along)?, along > length)
            }
            Shape::Parallel {
                middle,
                half_length,
                offset,
            } => {
                let along = place[1] - middle;
                (
                    (x.abs() <= offset).then_some(along)?,
                    along.abs() > half_length,
                )
            }
        };
        Some(Spot {
            along,
            width: self.width(along),
            beyond,
        })
    }

    pub fn width(&self, along: f32) -> f32 {
        let between_lines = match self.shape {
            // Beyond a right angle the arms are no longer in the way.
            Shape::Hinged { half_angle, .. } if half_angle[1] < 0.0 => 2.0 * along,
            Shape::Hinged { half_angle, .. } => 2.0 * along * half_angle[0],
            Shape::Parallel { offset, .. } => 2.0 * offset,
        };
        between_lines - self.thickness
    }

    /// Place in the video, `aside` pixels beside the line on which the arms meet.
    pub fn point(&self, along: f32, aside: f32) -> [f32; 2] {
        let [x, y] = Arena::STANDARD.center;
        match self.shape {
            Shape::Hinged {
                direction: [dx, dy],
                ..
            } => [x + dx * along - dy * aside, y + dy * along + dx * aside],
            Shape::Parallel { middle, .. } => [x + aside, middle + along],
        }
    }
}
