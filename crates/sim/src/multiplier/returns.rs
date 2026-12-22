use std::collections::VecDeque;

use sekans_styles::Mouth;

use crate::physics::World;
use crate::{Arena, Speed, StepRate};

use super::births::ball_clearance;
use super::effect::Effect;
use super::random::Random;
use super::solids::Solids;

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
    /// Where it is shown as a balloon. A balloon only comes out right there. If that takes too long,
    /// it bursts and is gone for a moment.
    pub balloon: Option<[f32; 2]>,
}

/// What happens to a ball that waits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Change {
    /// It comes out at this place.
    Appears([f32; 2]),
    /// The balloon is gone; the ball comes out later.
    Bursts,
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
    /// Steps that a balloon takes to burst.
    bursting: u64,
    /// Centers of the balls around a place. Kept only for its memory.
    nearby: Vec<[f32; 2]>,
}

impl Returns {
    const TRIES_PER_SECOND: u32 = 1920;
    /// Seconds.
    const PATIENCE: f32 = 0.35;
    /// How far from its balloon a ball may come out, in ball radii. Looks like the same place.
    const BALLOON_REACH: f32 = 3.0;
    /// Places to try next to the own one, in both directions.
    const NEIGHBORS: i16 = 6;

    pub fn new(rate: StepRate, max_balls: usize) -> Self {
        Self {
            queue: VecDeque::with_capacity(2 * max_balls),
            children: 0,
            met: (0, 0),
            tries: (Self::TRIES_PER_SECOND / rate.hz()) as usize,
            patience: (Self::PATIENCE * rate.hz() as f32) as u64,
            // One frame more, so that it is really gone in between.
            bursting: (Effect::BURSTING * rate.hz() as f32).ceil() as u64
                + u64::from(rate.steps_per_frame(Speed::Normal)),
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

    /// Tries the first balls of the queue and calls `change` for each to which something happens.
    pub fn step(
        &mut self,
        tick: u64,
        opening: Option<&Mouth>,
        world: &mut World,
        solids: &Solids,
        random: &mut Random,
        mut change: impl FnMut(&mut World, &mut Random, Return, Change),
    ) {
        if let Some(mouth) = opening
            && mouth.number > self.met.0
        {
            self.met = (mouth.number, tick);
        }
        let mut searches = 1;
        for _ in 0..self.tries.min(self.queue.len()) {
            let Some(mut entry) = self.queue.pop_front() else {
                break;
            };
            let is_ready = entry.meeting <= self.met.0
                && tick >= entry.from
                && !(entry.is_child && world.is_held(entry.ball as usize));
            let mut place = None;
            if is_ready {
                let mouth = opening.filter(|mouth| mouth.number == entry.meeting);
                place = mouth.and_then(|mouth| self.place(entry, mouth, world, solids, random));
                let since = self.met.1.max(entry.from);
                let mut is_late = entry.meeting < self.met.0 || tick >= since + self.patience;
                if let Some([x, y]) = entry.balloon {
                    let reach = Self::BALLOON_REACH * world.settings().ball_radius;
                    place = place.filter(|place| (place[0] - x).hypot(place[1] - y) <= reach);
                    if place.is_none() && is_late {
                        change(world, random, entry, Change::Bursts);
                        entry.balloon = None;
                        entry.from = tick + self.bursting;
                    }
                    is_late = false;
                }
                if place.is_none() && is_late && searches > 0 {
                    searches -= 1;
                    place = search(world, solids, world.center(entry.ball as usize), random);
                }
            }
            match place {
                Some(place) => {
                    self.children -= usize::from(entry.is_child);
                    change(world, random, entry, Change::Appears(place));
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
        solids: &Solids,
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
            let (mut low, mut high) = (-free, free);
            if entry.balloon.is_some() {
                // Anywhere else would be too far from the balloon.
                let aside = mouth.meeting_aside();
                let reach = 0.8 * Self::BALLOON_REACH * radius;
                (low, high) = (low.max(aside - reach), high.min(aside + reach));
                if low > high {
                    continue;
                }
            }
            let place = mouth.point(along, random.between(low, high));
            let fits = mouth.locate(place).is_some() && solids.clearance(world, place) >= 0.0;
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
fn search(world: &World, solids: &Solids, home: [f32; 2], random: &mut Random) -> Option<[f32; 2]> {
    const TRIES: u16 = 30;
    let radius = world.settings().ball_radius;
    (1..=TRIES).find_map(|number| {
        let distance = 2.0 * Arena::STANDARD.radius * f32::from(number) / f32::from(TRIES);
        let [dx, dy] = random.in_disc(distance);
        let place = [home[0] + dx, home[1] + dy];
        let is_free = solids.clearance(world, place) >= 0.0
            && ball_clearance(active_balls(world), radius, place) >= 0.0;
        is_free.then_some(place)
    })
}

fn active_balls(world: &World) -> impl Iterator<Item = [f32; 2]> {
    (0..world.len())
        .filter(|&ball| !world.is_held(ball))
        .map(|ball| world.center(ball))
}
