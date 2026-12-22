use std::collections::VecDeque;

use crate::physics::World;
use crate::{Arena, StepRate};

use super::random::Random;
use super::solids::{Solids, separates};

/// A ball that is about to appear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Birth {
    /// Ball that caused it and next to which it appears.
    pub parent: u32,
    /// Strength of the hit that caused it.
    pub intensity: f32,
    /// Set once there was no room. From this step on, the ball appears anyway.
    pub wait_until: Option<u64>,
}

/// Queue of new balls, which lets them appear in quick succession instead of all at once.
pub(super) struct Births {
    queue: VecDeque<Birth>,
    /// Steps per second.
    hz: u32,
    /// Balls that may appear in this step.
    left: usize,
    /// Part of a ball that is left over for the next step, times `hz`.
    rest: u32,
    /// Steps that a ball waits for room.
    patience: u64,
    /// Centers of the balls around a parent. Kept only for its memory.
    nearby: Vec<[f32; 2]>,
}

impl Births {
    const PER_SECOND: u32 = 960;
    /// Seconds.
    const PATIENCE: f32 = 0.25;
    /// Distance of a child from its parent, in ball diameters.
    const DISTANCE: f32 = 1.02;
    const DIRECTIONS: u32 = 8;

    pub fn new(rate: StepRate, max_balls: usize) -> Self {
        Self {
            queue: VecDeque::with_capacity(max_balls),
            hz: rate.hz(),
            left: 0,
            rest: 0,
            patience: (Self::PATIENCE * rate.hz() as f32) as u64,
            nearby: Vec::with_capacity(64),
        }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    #[cfg(test)]
    pub fn capacity(&self) -> usize {
        self.queue.capacity() + self.nearby.capacity()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }

    pub fn plan(&mut self, birth: Birth) {
        self.queue.push_back(birth);
    }

    pub fn start_step(&mut self) {
        // Less than one per step at the highest rate.
        let due = self.rest + Self::PER_SECOND;
        self.rest = due % self.hz;
        self.left = ((due / self.hz) as usize).min(self.queue.len());
    }

    /// Next ball of this step and its center.
    pub fn next(
        &mut self,
        tick: u64,
        world: &World,
        solids: &Solids,
        random: &mut Random,
    ) -> Option<(Birth, [f32; 2])> {
        while self.left > 0 {
            self.left -= 1;
            let mut birth = self.queue.pop_front()?;
            // A parent that is stuck between the arms comes back soon.
            if !world.is_held(birth.parent as usize) {
                let (place, is_free) = self.place(birth.parent, world, solids, random);
                if is_free || birth.wait_until.is_some_and(|end| tick >= end) {
                    return Some((birth, place));
                }
            }
            // Others may have room now.
            birth.wait_until.get_or_insert(tick + self.patience);
            self.queue.push_back(birth);
        }
        None
    }

    /// Best place next to the parent, and whether it touches no other ball.
    ///
    /// The place is inside of the circle and on the same side of the arms. If there is none, it is
    /// the center of the parent; the two then glide apart.
    fn place(
        &mut self,
        parent: u32,
        world: &World,
        solids: &Solids,
        random: &mut Random,
    ) -> ([f32; 2], bool) {
        let radius = world.settings().ball_radius;
        let start = world.center(parent as usize);
        let step = 2.0 * radius * Self::DISTANCE;
        let reach = step + 2.0 * radius;
        self.nearby.clear();
        self.nearby.extend(
            (0..world.len())
                .filter(|&ball| ball != parent as usize && !world.is_held(ball))
                .map(|ball| world.center(ball))
                .filter(|center| {
                    let (x, y) = (center[0] - start[0], center[1] - start[1]);
                    x * x + y * y < reach * reach
                }),
        );

        let mut best = (start, f32::MIN);
        let [dx, dy] = random.direction().map(|value| value * step);
        for turn in 0..Self::DIRECTIONS {
            let angle = turn as f32 * std::f32::consts::TAU / Self::DIRECTIONS as f32;
            let (sin, cos) = angle.sin_cos();
            let place = [
                start[0] + dx * cos - dy * sin,
                start[1] + dx * sin + dy * cos,
            ];
            if solids.clearance(world, place) < 0.0
                || solids.arms.iter().any(|arm| separates(arm, start, place))
            {
                continue;
            }
            let clearance = ball_clearance(self.nearby.iter().copied(), radius, place);
            if clearance >= 0.0 {
                return (place, true);
            }
            if clearance > best.1 {
                best = (place, clearance);
            }
        }
        (best.0, false)
    }
}

/// Distance to the closest of the other balls, negative if they overlap.
pub(super) fn ball_clearance(
    others: impl Iterator<Item = [f32; 2]>,
    radius: f32,
    place: [f32; 2],
) -> f32 {
    let closest = others
        .map(|other| {
            let (x, y) = (other[0] - place[0], other[1] - place[1]);
            x * x + y * y
        })
        .fold(f32::MAX, f32::min);
    closest.sqrt() - 2.0 * radius
}

/// Place for one of the first balls: in the middle between these two heights, relative to the center
/// of the circle, if possible, and apart from the others.
pub(super) fn starting_place(
    world: &World,
    solids: &Solids,
    heights: [f32; 2],
    random: &mut Random,
) -> [f32; 2] {
    /// Tries in the middle, and in total.
    const TRIES: [u32; 2] = [100, 400];
    let radius = world.settings().ball_radius;
    let Arena {
        center: [x, y],
        radius: limit,
    } = Arena::STANDARD;
    let mut best = ([x, y], f32::MIN);
    for number in 0..TRIES[1] {
        let place = if number < TRIES[0] {
            [
                x + random.between(-0.35, 0.35) * limit,
                y - random.between(heights[0], heights[1]) * limit,
            ]
        } else {
            let [dx, dy] = random.in_disc(limit);
            [x + dx, y + dy]
        };
        let others = (0..world.len()).map(|ball| world.center(ball));
        let clearance = solids
            .clearance(world, place)
            .min(ball_clearance(others, radius, place));
        if clearance >= 0.0 {
            return place;
        }
        if clearance > best.1 {
            best = (place, clearance);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{Arm, WorldSettings};

    const RADIUS: f32 = 9.0;
    const X: f32 = Arena::STANDARD.center[0];
    const Y: f32 = Arena::STANDARD.center[1];

    fn world(arms: &[Arm]) -> World {
        let settings = WorldSettings {
            gravity: 0.0,
            bounce: 1.0,
            max_speed: 1600.0,
            max_balls: 1000,
            ball_radius: RADIUS,
            hub_radius: 0.0,
            floor: None,
        };
        World::new(settings, arms)
    }

    fn birth(parent: u32) -> Birth {
        Birth {
            parent,
            intensity: 1.0,
            wait_until: None,
        }
    }

    fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
        (a[0] - b[0]).hypot(a[1] - b[1])
    }

    #[test]
    fn a_child_appears_next_to_its_parent() {
        // On the right of an arm that touches the parent, at the wall, and free.
        let arm = Arm {
            ends: [[X, Y - 100.0], [X, Y + 100.0]],
            thickness: 6.0,
        };
        let solids = Solids {
            arms: vec![arm],
            filling: None,
        };
        for start in [[X + 12.0, Y], [X, Y + 391.0], [X + 200.0, Y]] {
            for seed in 0..50 {
                let mut world = world(&[arm]);
                world.add_ball(start, [0.0, 0.0]);
                let mut births = Births::new(world.step_rate(), 10);
                births.plan(birth(0));
                births.start_step();
                let (_, place) = births
                    .next(1, &world, &solids, &mut Random::new(seed))
                    .expect("there is room");
                let from_parent = distance(place, start);
                assert!((18.0..19.0).contains(&from_parent), "{from_parent}");
                assert!(distance(place, [X, Y]) <= 391.0);
                if start[1] == Y {
                    assert!(place[0] >= X + 12.0, "on the other side of the arm");
                }
            }
        }
    }

    #[test]
    fn a_child_stays_on_the_side_of_a_parent_that_is_pressed_into_an_arm() {
        // Then there would also be room behind the arm.
        let arm = Arm {
            ends: [[X, Y - 100.0], [X, Y + 100.0]],
            thickness: 6.0,
        };
        let solids = Solids {
            arms: vec![arm],
            filling: None,
        };
        let start = [X + 3.0, Y];
        for seed in 0..50 {
            // Without the arm, or it would push the parent away at once.
            let mut world = world(&[]);
            world.add_ball(start, [0.0, 0.0]);
            let mut births = Births::new(world.step_rate(), 10);
            births.plan(birth(0));
            births.start_step();
            let (_, place) = births
                .next(1, &world, &solids, &mut Random::new(seed))
                .expect("there is room");
            assert!(place[0] > X, "seed {seed}: {place:?}");
        }
    }

    #[test]
    fn a_child_waits_for_room_but_not_forever() {
        // Densely packed around the parent.
        let mut world = world(&[]);
        for row in -4..=4i16 {
            for column in -4..=4i16 {
                let shift = 9.0 * f32::from(row % 2);
                world.add_ball(
                    [
                        X + 18.0 * f32::from(column) + shift,
                        Y + 15.6 * f32::from(row),
                    ],
                    [0.0, 0.0],
                );
            }
        }
        let parent = 40;
        assert!(distance(world.center(parent), [X, Y]) < 0.1);
        let mut births = Births::new(world.step_rate(), 100);
        let mut random = Random::new(1);
        births.plan(birth(parent as u32));
        for tick in 1..=60 {
            births.start_step();
            assert_eq!(
                births.next(tick, &world, &Solids::default(), &mut random),
                None
            );
        }
        assert_eq!(births.len(), 1);
        births.start_step();
        let (_, place) = births
            .next(61, &world, &Solids::default(), &mut random)
            .unwrap();
        assert!(distance(place, [X, Y]) < 19.0);
        assert!(births.is_empty());
    }

    #[test]
    fn only_a_few_balls_appear_per_step() {
        let mut world = world(&[]);
        world.add_ball([X, Y], [0.0, 0.0]);
        let mut births = Births::new(world.step_rate(), 100);
        let mut random = Random::new(1);
        for _ in 0..10 {
            births.plan(birth(0));
        }
        let mut per_step = Vec::new();
        for tick in 1..=4 {
            births.start_step();
            let born =
                std::iter::from_fn(|| births.next(tick, &world, &Solids::default(), &mut random));
            per_step.push(born.count());
        }
        assert_eq!(per_step, [4, 4, 2, 0]);
    }

    #[test]
    fn balls_also_appear_at_the_highest_rate() {
        // 1920 steps per second for 960 balls.
        let settings = WorldSettings {
            max_speed: 2500.0,
            ball_radius: 2.0,
            ..world(&[]).settings().clone()
        };
        let mut world = World::new(settings, &[]);
        assert_eq!(world.step_rate(), StepRate::Hz1920);
        world.add_ball([X, Y], [0.0, 0.0]);
        let mut births = Births::new(world.step_rate(), 100);
        let mut random = Random::new(1);
        (0..10).for_each(|_| births.plan(birth(0)));
        let mut born = 0;
        for tick in 1..=10 {
            births.start_step();
            born +=
                std::iter::from_fn(|| births.next(tick, &world, &Solids::default(), &mut random))
                    .count();
        }
        assert_eq!(born, 5);
    }
}
