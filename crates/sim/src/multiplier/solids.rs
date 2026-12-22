use sekans_styles::{Arm, Motion};

use crate::Arena;
use crate::physics::World;

/// The moving solid parts of the circle at one moment.
#[derive(Debug, Default)]
pub(super) struct Solids {
    pub arms: Vec<Arm>,
    /// Triangle that the arms only surround.
    pub filling: Option<[[f32; 2]; 3]>,
}

impl Solids {
    /// Where everything is after `time` simulated seconds.
    pub fn new(motion: &dyn Motion, time: f64) -> Self {
        let mut solids = Self::default();
        solids.place(motion, time);
        solids
    }

    /// Moves everything to where it is after `time` simulated seconds.
    pub fn place(&mut self, motion: &dyn Motion, time: f64) {
        motion.place(time, &mut self.arms);
        self.filling = motion.filling(&self.arms);
    }

    /// Distance of a ball to the closest solid part, negative inside of it.
    pub fn clearance(&self, world: &World, place: [f32; 2]) -> f32 {
        if self
            .filling
            .is_some_and(|corners| is_inside(corners, place))
        {
            return f32::MIN;
        }
        let radius = world.settings().ball_radius;
        let hub_radius = world.settings().hub_radius;
        let Arena {
            center,
            radius: limit,
        } = Arena::STANDARD;
        let from_center = (place[0] - center[0]).hypot(place[1] - center[1]);
        let mut clearance = limit - from_center - radius;
        if hub_radius > 0.0 {
            clearance = clearance.min(from_center - hub_radius - radius);
        }
        if let Some(floor) = world.settings().floor {
            clearance = clearance.min(floor - place[1] - radius);
        }
        for arm in &self.arms {
            clearance = clearance.min(distance(arm, place) - arm.thickness / 2.0 - radius);
        }
        clearance
    }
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
fn distance(arm: &Arm, place: [f32; 2]) -> f32 {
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

/// Whether a place is inside of a triangle.
fn is_inside(corners: [[f32; 2]; 3], place: [f32; 2]) -> bool {
    let side = |from: usize, to: usize| {
        let ([ax, ay], [bx, by]) = (corners[from], corners[to]);
        (bx - ax) * (place[1] - ay) - (by - ay) * (place[0] - ax)
    };
    let sides = [side(0, 1), side(1, 2), side(2, 0)];
    sides.iter().all(|&side| side > 0.0) || sides.iter().all(|&side| side < 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_triangle_has_an_inside_whatever_the_order_of_its_corners() {
        let corners = [[0.0, 0.0], [10.0, 0.0], [5.0, -10.0]];
        let turned = [corners[1], corners[0], corners[2]];
        for corners in [corners, turned] {
            assert!(is_inside(corners, [5.0, -5.0]));
            assert!(!is_inside(corners, [5.0, 1.0]));
            assert!(!is_inside(corners, [1.0, -9.0]));
        }
    }
}
