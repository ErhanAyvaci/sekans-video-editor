use crate::CENTER;

/// Space between two arms that meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mouth {
    /// Counts the meetings, starting at 1.
    pub number: u32,
    pub shape: MouthShape,
    /// Of each arm.
    pub thickness: f32,
}

/// Lengths and angles go to the middle lines of the arms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouthShape {
    /// Both arms start at the center of the circle.
    Hinged {
        /// Where they meet, as a vector of length 1.
        direction: [f32; 2],
        /// Sine and cosine of the angle between `direction` and each arm, which goes from 0 to pi.
        half_angle: [f32; 2],
        length: f32,
    },
    /// Both arms are parallel.
    Parallel {
        /// Direction from the first to the second arm, and along both.
        across: [f32; 2],
        lengthwise: [f32; 2],
        /// Place of their middle, lengthwise from the center of the circle.
        middle: f32,
        half_length: f32,
        /// Place of each arm across, from the center of the circle.
        lines: [f32; 2],
        /// Where they press the balls, on the same scale.
        meeting: f32,
    },
}

/// Where a ball is in a mouth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Distance from the hinge, or from the middle of the arms.
    pub along: f32,
    /// Free space across the mouth at this place. Negative if the arms overlap.
    pub width: f32,
    /// Farther out than the ends of the arms.
    pub beyond: bool,
}

impl Mouth {
    /// Angle of the direction in which the arms press.
    pub fn pressing(&self) -> f32 {
        match self.shape {
            // They meet on a vertical line.
            MouthShape::Hinged { .. } => 0.0,
            MouthShape::Parallel { across, .. } => across[1].atan2(across[0]),
        }
    }

    /// `None` outside of the mouth. It goes on beyond the ends of the arms, up to the circle.
    pub fn locate(&self, place: [f32; 2]) -> Option<Spot> {
        let [x, y] = [0, 1].map(|axis| place[axis] - CENTER[axis]);
        let (along, beyond) = match self.shape {
            MouthShape::Hinged {
                direction: [dx, dy],
                half_angle,
                length,
            } => {
                let along = x.hypot(y);
                let is_inside = dx * x + dy * y >= along * half_angle[1];
                (is_inside.then_some(along)?, along > length)
            }
            MouthShape::Parallel {
                across,
                lengthwise,
                middle,
                half_length,
                lines,
                ..
            } => {
                let along = lengthwise[0] * x + lengthwise[1] * y - middle;
                let line = across[0] * x + across[1] * y;
                let is_inside = lines[0] <= line && line <= lines[1];
                (is_inside.then_some(along)?, along.abs() > half_length)
            }
        };
        Some(Spot {
            along,
            width: self.width(along),
            beyond,
        })
    }

    /// Whether the arms are still a right angle or more away from the meeting. Balls that are
    /// caught so early would be gone for too long.
    pub fn is_wide(&self) -> bool {
        /// Arms that wait at a right angle miss it by a rounding error.
        const ALMOST: f32 = 1e-6;
        matches!(self.shape, MouthShape::Hinged { half_angle, .. } if half_angle[1] < ALMOST)
    }

    /// Free space across the mouth at this place. Negative if the arms overlap.
    pub fn width(&self, along: f32) -> f32 {
        let between_lines = match self.shape {
            // Beyond a right angle the arms are no longer in the way.
            MouthShape::Hinged { half_angle, .. } if half_angle[1] < 0.0 => 2.0 * along,
            MouthShape::Hinged { half_angle, .. } => 2.0 * along * half_angle[0],
            MouthShape::Parallel { lines, .. } => lines[1] - lines[0],
        };
        between_lines - self.thickness
    }

    /// Place in the video, `aside` pixels beside the line in the middle between the arms.
    pub fn point(&self, along: f32, aside: f32) -> [f32; 2] {
        let [x, y] = CENTER;
        match self.shape {
            MouthShape::Hinged {
                direction: [dx, dy],
                ..
            } => [x + dx * along - dy * aside, y + dy * along + dx * aside],
            MouthShape::Parallel { lines, .. } => {
                self.parallel_point(along, (lines[0] + lines[1]) / 2.0 + aside)
            }
        }
    }

    /// Where in the video the arms press a ball that is caught at this place. They do not reach
    /// balls beyond their ends.
    pub fn meeting_point(&self, place: [f32; 2], spot: Spot) -> [f32; 2] {
        if spot.beyond {
            return place;
        }
        match self.shape {
            MouthShape::Hinged { .. } => self.point(spot.along, 0.0),
            MouthShape::Parallel { meeting, .. } => self.parallel_point(spot.along, meeting),
        }
    }

    /// How far the place where the arms press is from the middle between them, as for
    /// [`point`](Self::point).
    pub fn meeting_aside(&self) -> f32 {
        match self.shape {
            MouthShape::Hinged { .. } => 0.0,
            MouthShape::Parallel { lines, meeting, .. } => meeting - (lines[0] + lines[1]) / 2.0,
        }
    }

    /// Pushes a ball that is caught between the arms ahead of them, so that they do not run over it.
    /// It is this wide across. In the middle if there is no room.
    pub fn keep_between(&self, place: [f32; 2], along: f32, half_width: f32) -> [f32; 2] {
        let margin = self.thickness / 2.0 + half_width;
        let center = CENTER;
        let [x, y] = [0, 1].map(|axis| place[axis] - center[axis]);
        match self.shape {
            MouthShape::Hinged {
                direction: [dx, dy],
                half_angle: [sin, cos],
                length,
            } if along <= length => {
                let widest = sin.atan2(cos) - (margin / along).min(1.0).asin();
                let widest = widest.max(0.0);
                let angle = (dx * y - dy * x).atan2(dx * x + dy * y);
                if angle.abs() <= widest {
                    return place;
                }
                let distance = x.hypot(y);
                let (sin, cos) = angle.clamp(-widest, widest).sin_cos();
                [
                    center[0] + distance * (dx * cos - dy * sin),
                    center[1] + distance * (dy * cos + dx * sin),
                ]
            }
            MouthShape::Parallel {
                across,
                lines,
                half_length,
                ..
            } if along.abs() <= half_length => {
                let line = across[0] * x + across[1] * y;
                let (low, high) = (lines[0] + margin, lines[1] - margin);
                let wanted = if low < high {
                    line.clamp(low, high)
                } else {
                    (low + high) / 2.0
                };
                [0, 1].map(|axis| place[axis] + (wanted - line) * across[axis])
            }
            // Beyond the ends nothing comes closer.
            _ => place,
        }
    }

    fn parallel_point(&self, along: f32, line: f32) -> [f32; 2] {
        let MouthShape::Parallel {
            across,
            lengthwise,
            middle,
            ..
        } = self.shape
        else {
            unreachable!("only for parallel arms");
        };
        [0, 1].map(|axis| CENTER[axis] + line * across[axis] + (middle + along) * lengthwise[axis])
    }
}
