use super::Arm;
use super::vec2::Vec2;

/// The outer circle, the arms and the hub, with the center of the circle as the origin.
///
/// They move without being influenced by the balls. No ball ever changes from one side of an arm
/// to the other, except around an end. For this every test looks at where the ball was at the
/// start of the step, when it was on the correct side: seen from the moving arm, its way must not
/// cross the middle line.
pub(super) struct Boundary {
    /// Farthest place of a ball.
    limit: f32,
    ball_radius: f32,
    /// Closest place of a ball. 0 without a hub.
    hub_limit: f32,
    /// Lowest place of a ball. Infinite without a floor.
    floor_limit: f32,
    /// Seconds per step.
    dt: f32,
    /// Longest way of a ball by its own speed in one step.
    stride: f32,
    /// Longest way of any arm in the current step.
    arm_stride: f32,
    arms: Vec<MovingArm>,
    /// All arms, for balls that did not take part in a step yet.
    all: Vec<u32>,
}

#[derive(Clone, Copy)]
struct MovingArm {
    /// At the start and at the end of the current step.
    before: Pose,
    now: Pose,
    /// Distance that the center of a ball keeps from the middle line.
    clearance: f32,
}

/// Middle line of an arm.
#[derive(Clone, Copy)]
struct Pose {
    from: Vec2,
    direction: Vec2,
    length: f32,
}

impl Pose {
    fn new(arm: &Arm) -> Self {
        let [from, to] = arm.ends.map(|end| Vec2::from(end) - super::ORIGIN);
        let length = (to - from).length();
        Self {
            from,
            direction: if length > 0.0 {
                (to - from) * (1.0 / length)
            } else {
                Vec2::new(1.0, 0.0)
            },
            length,
        }
    }

    fn to(&self) -> Vec2 {
        self.from + self.direction * self.length
    }

    /// Position along the middle line, counted from its start, and beside it.
    fn local(&self, place: Vec2) -> (f32, f32) {
        let offset = place - self.from;
        (self.direction.dot(offset), self.direction.cross(offset))
    }
}

/// Solid part that a ball can touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Wall,
    Hub,
    Floor,
    Arm(u32),
}

/// How to separate a ball from a part.
#[derive(Debug, Clone, Copy)]
pub(super) struct Touch {
    /// Nearest allowed place of the ball.
    pub place: Vec2,
    /// Direction from the ball into the part.
    pub normal: Vec2,
    /// How far the ball is inside the part. Negative for a small distance.
    pub depth: f32,
    /// Speed of the part along `normal`.
    pub speed: f32,
}

/// Line on which the center of a ball moves while it touches a part.
#[derive(Clone, Copy)]
enum Edge {
    Line { point: Vec2, direction: Vec2 },
    Circle { center: Vec2, radius: f32 },
}

impl Boundary {
    pub fn new(
        radius: f32,
        hub_radius: f32,
        floor: Option<f32>,
        arms: &[Arm],
        ball_radius: f32,
        max_speed: f32,
        dt: f32,
    ) -> Self {
        let arms: Vec<_> = arms
            .iter()
            .map(|arm| MovingArm {
                before: Pose::new(arm),
                now: Pose::new(arm),
                clearance: arm.thickness / 2.0 + ball_radius,
            })
            .collect();
        Self {
            limit: radius - ball_radius,
            ball_radius,
            hub_limit: if hub_radius > 0.0 {
                hub_radius + ball_radius
            } else {
                0.0
            },
            floor_limit: floor.map_or(f32::INFINITY, |floor| floor - super::ORIGIN.y - ball_radius),
            dt,
            stride: max_speed * dt,
            arm_stride: 0.0,
            all: (0..arms.len() as u32).collect(),
            arms,
        }
    }

    /// Starts a step that ends with the arms at these places.
    pub fn move_arms(&mut self, arms: &[Arm]) {
        assert_eq!(arms.len(), self.arms.len(), "the number of arms is fixed");
        self.arm_stride = 0.0;
        for (moving, arm) in self.arms.iter_mut().zip(arms) {
            moving.now = Pose::new(arm);
            let (before, now) = (&moving.before, &moving.now);
            let stride = (now.from - before.from)
                .length()
                .max((now.to() - before.to()).length());
            assert!(stride.is_finite(), "an arm needs a real place");
            self.arm_stride = self.arm_stride.max(stride);
        }
    }

    /// Ends the step, so that new balls are placed next to the arms where they are now.
    pub fn finish_step(&mut self) {
        for arm in &mut self.arms {
            arm.before = arm.now;
        }
    }

    /// Farthest that a ball may be from its place at the start of the step before it is confined.
    /// Only then `find_near_arms` finds every arm that matters.
    pub fn reach(&self) -> f32 {
        self.stride + 0.5 * self.ball_radius
    }

    /// Appends the arms that a ball can meet during the step.
    pub fn find_near_arms(&self, start: Vec2, near: &mut Vec<u32>) {
        let way = self.reach() + 2.0 * self.arm_stride + 1.0;
        for (index, arm) in self.arms.iter().enumerate() {
            let (along, beside) = arm.before.local(start);
            let past = along - along.clamp(0.0, arm.before.length);
            let distance = arm.clearance + way;
            if past * past + beside * beside < distance * distance {
                near.push(index as u32);
            }
        }
    }

    pub fn touch(&self, part: Part, start: Vec2, place: Vec2, margin: f32) -> Option<Touch> {
        match part {
            Part::Wall => self.touch_wall(place, margin),
            Part::Hub => self.touch_hub(place, margin),
            Part::Floor => self.touch_floor(place, margin),
            Part::Arm(arm) => self.touch_arm(arm, start, place, 1.0, margin),
        }
    }

    fn touch_wall(&self, place: Vec2, margin: f32) -> Option<Touch> {
        let near = (self.limit - margin).max(0.0);
        if place.length_squared() <= near * near {
            return None;
        }
        let distance = place.length();
        let normal = place * (1.0 / distance);
        Some(Touch {
            place: normal * self.limit,
            normal,
            depth: distance - self.limit,
            speed: 0.0,
        })
    }

    fn touch_hub(&self, place: Vec2, margin: f32) -> Option<Touch> {
        let far = self.hub_limit + margin;
        if self.hub_limit <= 0.0 || place.length_squared() >= far * far {
            return None;
        }
        let distance = place.length();
        let outwards = if distance > 0.0 {
            place * (1.0 / distance)
        } else {
            Vec2::new(0.0, -1.0)
        };
        Some(Touch {
            place: outwards * self.hub_limit,
            normal: -outwards,
            depth: self.hub_limit - distance,
            speed: 0.0,
        })
    }

    fn touch_floor(&self, place: Vec2, margin: f32) -> Option<Touch> {
        (place.y > self.floor_limit - margin).then(|| Touch {
            place: Vec2::new(place.x, self.floor_limit),
            normal: Vec2::new(0.0, 1.0),
            depth: place.y - self.floor_limit,
            speed: 0.0,
        })
    }

    /// Contact of a ball that moved from `start` to `place` during the step. A `share` below 1
    /// lets the ball overlap the arm, but never change the side.
    fn touch_arm(
        &self,
        arm: u32,
        start: Vec2,
        place: Vec2,
        share: f32,
        margin: f32,
    ) -> Option<Touch> {
        let MovingArm {
            before,
            now,
            clearance,
        } = &self.arms[arm as usize];
        let clearance = clearance * share;
        let far = clearance + margin;

        let (start_along, start_beside) = before.local(start);
        let side = if start_beside < 0.0 { -1.0 } else { 1.0 };
        let (along, beside) = now.local(place);
        let beside = beside * side;
        if beside >= far {
            return None;
        }
        let nearest_along = along.clamp(0.0, now.length);
        let nearest = now.from + now.direction * nearest_along;
        let outwards = now.direction.perpendicular() * side;

        let crossed = beside < 0.0 && {
            let start_beside = start_beside.abs();
            let part = start_beside / (start_beside - beside);
            let crossing = start_along + (along - start_along) * part;
            // Where the ball does not fit between end and circle, the way around is closed too.
            (crossing > 0.0 || !self.is_open(now.from, arm))
                && (crossing < now.length || !self.is_open(now.to(), arm))
        };
        let (place, outwards, depth) = if crossed {
            // Straight back to the correct side, which next to a round end is less far.
            let past = along - nearest_along;
            let back = (clearance * clearance - past * past).max(0.0).sqrt();
            let target = now.from + now.direction * along + outwards * back;
            let outwards = if clearance > 0.0 {
                (target - nearest) * (1.0 / (target - nearest).length())
            } else {
                outwards
            };
            (target, outwards, (target - place).dot(outwards))
        } else {
            let offset = place - nearest;
            let squared = offset.length_squared();
            if squared >= far * far {
                return None;
            }
            let distance = squared.sqrt();
            let outwards = if distance > 0.0 {
                offset * (1.0 / distance)
            } else {
                outwards
            };
            (
                nearest + outwards * clearance,
                outwards,
                clearance - distance,
            )
        };
        // An arm is rigid, so the speed changes evenly from one end to the other. Its thickness
        // does not matter: turning moves the surface across the normal.
        let from_way = now.from - before.from;
        let to_way = now.to() - before.to();
        let position = if now.length > 0.0 {
            nearest_along / now.length
        } else {
            0.0
        };
        let way = from_way + (to_way - from_way) * position;
        Some(Touch {
            place,
            normal: -outwards,
            depth,
            speed: -way.dot(outwards) / self.dt,
        })
    }

    /// Whether a ball fits between the circle and this end of an arm.
    fn is_open(&self, end: Vec2, arm: u32) -> bool {
        end.length() + self.arms[arm as usize].clearance <= self.limit
    }

    /// Moves a ball out of all parts. The result is always inside of the circle and on the same
    /// side of the arms as `start`.
    ///
    /// Closing arms can push a ball ahead of them much faster than they move, like a wet pip
    /// between two fingers. There the ball is allowed to overlap the arms instead.
    pub fn confine(&self, near: &[u32], start: Vec2, place: Vec2) -> Vec2 {
        let target = self.solve(near, start, place, 1.0);
        // The last part lets a ball that already overlaps come out within a few steps.
        let limit =
            (place - start).length().max(self.stride) + self.arm_stride + 0.1 * self.ball_radius;
        let too_far = |target: Vec2| (target - start).length_squared() > limit * limit;
        if !too_far(target) || !self.is_squeezed(near, start, target) {
            return target;
        }
        // The largest share of the clearance with which the ball does not get too far.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..6 {
            let middle = 0.5 * (low + high);
            if too_far(self.solve(near, start, place, middle)) {
                high = middle;
            } else {
                low = middle;
            }
        }
        self.solve(near, start, place, low)
    }

    /// Whether a ball touches an arm and another arm, the hub or the floor.
    fn is_squeezed(&self, near: &[u32], start: Vec2, place: Vec2) -> bool {
        const MARGIN: f32 = 0.1;
        let arms = near
            .iter()
            .filter(|&&arm| self.touch_arm(arm, start, place, 1.0, MARGIN).is_some())
            .count();
        let touches_fixed_part =
            || self.touch_hub(place, MARGIN).is_some() || self.touch_floor(place, MARGIN).is_some();
        arms >= 2 || (arms == 1 && touches_fixed_part())
    }

    fn solve(&self, near: &[u32], start: Vec2, place: Vec2, share: f32) -> Vec2 {
        /// Remaining overlap that needs no more care.
        const TOLERANCE: f32 = 1e-3;
        const ROUNDS: usize = 4;

        let mut place = place;
        for round in 0..ROUNDS {
            let mut deepest = (TOLERANCE, None);
            for &arm in near {
                if let Some(touch) = self.touch_arm(arm, start, place, share, 0.0) {
                    if touch.depth > deepest.0 {
                        deepest = (touch.depth, Some(arm));
                    }
                    place = touch.place;
                }
            }
            if let Some(touch) = self.touch_hub(place, 0.0) {
                place = touch.place;
            }
            // The wall comes last: it pushes balls up from the floor, never into it.
            if let Some(touch) = self.touch_floor(place, 0.0) {
                place = touch.place;
            }
            if let Some(touch) = self.touch_wall(place, 0.0) {
                place = touch.place;
            }
            // Between two parts, taking turns converges slowly. There the ball belongs into the
            // corner, where it touches both.
            if round == 0 {
                continue;
            }
            let Some(arm) = deepest.1 else { break };
            if let Some(corner) = self.corner(arm, near, start, place, share) {
                place = corner;
            }
        }
        if let Some(touch) = self.touch_floor(place, 0.0) {
            place = touch.place;
        }
        match self.touch_wall(place, 0.0) {
            Some(touch) => touch.place,
            None => place,
        }
    }

    /// Closest place at which a ball touches the arm and the part next to it.
    fn corner(&self, arm: u32, near: &[u32], start: Vec2, place: Vec2, share: f32) -> Option<Vec2> {
        /// Pixels within which the other part has to be.
        const SEARCH: f32 = 1.0;
        let edge = self.arm_edge(arm, start, place, share);
        let mut other = None;
        let mut deepest = -SEARCH;
        let mut offer = |touch: Option<Touch>, edge: Edge| {
            if let Some(touch) = touch
                && touch.depth > deepest
            {
                deepest = touch.depth;
                other = Some(edge);
            }
        };
        for &index in near.iter().filter(|&&index| index != arm) {
            offer(
                self.touch_arm(index, start, place, share, SEARCH),
                self.arm_edge(index, start, place, share),
            );
        }
        let circle = |radius| Edge::Circle {
            center: Vec2::ZERO,
            radius,
        };
        offer(self.touch_hub(place, SEARCH), circle(self.hub_limit));
        offer(self.touch_wall(place, SEARCH), circle(self.limit));
        offer(
            self.touch_floor(place, SEARCH),
            Edge::Line {
                point: Vec2::new(0.0, self.floor_limit),
                direction: Vec2::new(1.0, 0.0),
            },
        );
        edge.crossing(other?, place)
    }

    fn arm_edge(&self, arm: u32, start: Vec2, place: Vec2, share: f32) -> Edge {
        let MovingArm {
            before,
            now,
            clearance,
        } = &self.arms[arm as usize];
        let clearance = clearance * share;
        let (along, _) = now.local(place);
        if (0.0..=now.length).contains(&along) {
            let side = if before.local(start).1 < 0.0 {
                -1.0
            } else {
                1.0
            };
            Edge::Line {
                point: now.from + now.direction.perpendicular() * (side * clearance),
                direction: now.direction,
            }
        } else {
            Edge::Circle {
                center: if along < 0.0 { now.from } else { now.to() },
                radius: clearance,
            }
        }
    }

    /// Nearest place for a new ball between two steps.
    pub fn free_place(&self, place: Vec2) -> Vec2 {
        self.solve(&self.all, place, place, 1.0)
    }
}

impl Edge {
    /// Common point of two edges that is closest to `near`.
    fn crossing(self, other: Self, near: Vec2) -> Option<Vec2> {
        let (point, direction, center, radius) = match (self, other) {
            (
                Self::Line { point, direction },
                Self::Line {
                    point: other_point,
                    direction: other_direction,
                },
            ) => {
                let slope = direction.cross(other_direction);
                if slope.abs() < 1e-4 {
                    return None;
                }
                let along = (other_point - point).cross(other_direction) / slope;
                return Some(point + direction * along);
            }
            (Self::Line { point, direction }, Self::Circle { center, radius })
            | (Self::Circle { center, radius }, Self::Line { point, direction }) => {
                (point, direction, center, radius)
            }
            (
                Self::Circle { center, radius },
                Self::Circle {
                    center: other_center,
                    radius: other_radius,
                },
            ) => {
                // The common points lie on a line across the connection of the centers.
                let offset = other_center - center;
                let distance = offset.length();
                if distance < 1e-4 {
                    return None;
                }
                let normal = offset * (1.0 / distance);
                let along =
                    (distance + (radius * radius - other_radius * other_radius) / distance) / 2.0;
                (
                    center + normal * along,
                    normal.perpendicular(),
                    center,
                    radius,
                )
            }
        };
        let middle = direction.dot(center - point);
        let beside = (center - point).cross(direction);
        let half = radius * radius - beside * beside;
        if half < 0.0 {
            return None;
        }
        let half = half.sqrt();
        let [first, second] = [middle - half, middle + half].map(|t| point + direction * t);
        let distance = |place: Vec2| (place - near).length_squared();
        Some(if distance(first) <= distance(second) {
            first
        } else {
            second
        })
    }
}
