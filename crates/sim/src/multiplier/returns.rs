use std::collections::VecDeque;

use crate::physics::{Arm, World};
use crate::{Arena, StepRate};

use super::births::{ball_clearance, solid_clearance};
use super::mouth::Mouth;
use super::random::Random;

/// A ball that comes out from between the arms once there is room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Return {
    /// The ball that was caught.
    pub ball: u32,
    /// Whether this is a new ball that follows it.
    pub is_child: bool,
    /// Meeting of the arms after which it may come out, and its place there.
    pub meeting: u32,
    pub along: f32,
    /// First step in which it may come out.
    pub from: u64,
}

/// Balls that wait between the arms.
///
/// They only come out where they touch nothing, so they never have to be pushed apart.
pub(super) struct Returns {
    queue: VecDeque<Return>,
    children: usize,
    /// Last meeting that is over, and the step in which it was.
    met: (u32, u64),
    /// Tries per step.
    tries: usize,
    /// Steps after which a ball may come out anywhere.
    patience: u64,
    /// Centers of the balls around a place. Kept only for its memory.
    nearby: Vec<[f32; 2]>,
}

impl Returns {
    const TRIES_PER_SECOND: u32 = 1920;
    /// Seconds.
    const PATIENCE: f32 = 0.35;
    /// Places to try next to the own one, in both directions.
    const NEIGHBORS: i16 = 6;

    pub fn new(rate: StepRate, max_balls: usize) -> Self {
        Self {
            queue: VecDeque::with_capacity(2 * max_balls),
            children: 0,
            met: (0, 0),
            tries: (Self::TRIES_PER_SECOND / rate.hz()) as usize,
            patience: (Self::PATIENCE * rate.hz() as f32) as u64,
            nearby: Vec::with_capacity(256),
        }
    }

    /// Number of new balls that are waiting.
    pub fn children(&self) -> usize {
        self.children
    }

    #[cfg(test)]
    pub fn capacity(&self) -> usize {
        self.queue.capacity() + self.nearby.capacity()
    }

    pub fn plan(&mut self, entry: Return) {
        self.children += usize::from(entry.is_child);
        self.queue.push_back(entry);
    }

    /// Forgets the new balls, but not those that were caught.
    pub fn drop_children(&mut self) {
        self.queue.retain(|entry| !entry.is_child);
        self.children = 0;
    }

    /// Tries the first balls of the queue and calls `appear` with the place of each that fits.
    pub fn step(
        &mut self,
        tick: u64,
        opening: Option<&Mouth>,
        world: &mut World,
        arms: &[Arm],
        random: &mut Random,
        mut appear: impl FnMut(&mut World, &mut Random, Return, [f32; 2]),
    ) {
        if let Some(mouth) = opening
            && mouth.number > self.met.0
        {
            self.met = (mouth.number, tick);
        }
        let mut searches = 1;
        for _ in 0..self.tries.min(self.queue.len()) {
            let Some(entry) = self.queue.pop_front() else {
                break;
            };
            let is_ready = entry.meeting <= self.met.0
                && tick >= entry.from
                && !(entry.is_child && world.is_held(entry.ball as usize));
            let mut place = None;
            if is_ready {
                let mouth = opening.filter(|mouth| mouth.number == entry.meeting);
                place = mouth.and_then(|mouth| self.place(entry, mouth, world, arms, random));
                let is_late = entry.meeting < self.met.0 || tick >= self.met.1 + self.patience;
                if place.is_none() && is_late && searches > 0 {
                    searches -= 1;
                    place = search(world, arms, world.center(entry.ball as usize), random);
                }
            }
            match place {
                Some(place) => {
                    self.children -= usize::from(entry.is_child);
                    appear(world, random, entry, place);
                }
                None => self.queue.push_back(entry),
            }
        }
    }

    /// Free place between the opening arms, as close as possible to where the ball was caught.
    fn place(
        &mut self,
        entry: Return,
        mouth: &Mouth,
        world: &World,
        arms: &[Arm],
        random: &mut Random,
    ) -> Option<[f32; 2]> {
        let radius = world.settings().ball_radius;
        let step = 2.04 * radius;
        let reach = f32::from(Self::NEIGHBORS) * step + 2.0 * radius;
        self.nearby.clear();
        for number in 0..=2 * Self::NEIGHBORS {
            // 0, 1, -1, 2, -2, ...
            let side = if number % 2 == 1 { 1.0 } else { -1.0 };
            let along = entry.along + side * f32::from((number + 1) / 2) * step;
            let free = mouth.width(along) / 2.0 - radius;
            if free <= 0.0 {
                continue;
            }
            let place = mouth.point(along, random.between(-free, free));
            let fits = mouth.locate(place).is_some() && solid_clearance(world, arms, place) >= 0.0;
            if !fits {
                continue;
            }
            // Only now, because most of the time the arms are still too close.
            if self.nearby.is_empty() {
                let [x, y] = mouth.point(entry.along, 0.0);
                let centers = active_balls(world);
                self.nearby.extend(centers.filter(|center| {
                    (center[1] - y).abs() < reach && (center[0] - x).abs() < reach
                }));
            }
            if ball_clearance(self.nearby.iter().copied(), radius, place) >= 0.0 {
                return Some(place);
            }
        }
        None
    }
}

/// Free place anywhere, rather close than far.
fn search(world: &World, arms: &[Arm], home: [f32; 2], random: &mut Random) -> Option<[f32; 2]> {
    const TRIES: u16 = 30;
    let radius = world.settings().ball_radius;
    (1..=TRIES).find_map(|number| {
        let distance = 2.0 * Arena::STANDARD.radius * f32::from(number) / f32::from(TRIES);
        let [dx, dy] = random.in_disc(distance);
        let place = [home[0] + dx, home[1] + dy];
        let is_free = solid_clearance(world, arms, place) >= 0.0
            && ball_clearance(active_balls(world), radius, place) >= 0.0;
        is_free.then_some(place)
    })
}

fn active_balls(world: &World) -> impl Iterator<Item = [f32; 2]> {
    (0..world.len())
        .filter(|&ball| !world.is_held(ball))
        .map(|ball| world.center(ball))
}
