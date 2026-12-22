//! Physics of equally large balls inside a circle with moving arms.
//!
//! For game modes only; preview, sound and export use [`Simulation`](crate::Simulation).
//!
//! One step works like this: move the balls as if nothing was in the way, find what touches, let
//! fast contacts bounce, let slow ones rest on each other, and finally move apart what still
//! overlaps. Balls may overlap a little when they are squeezed, but the circle and the arms are
//! never given up for that.

mod boundary;
mod contacts;
mod grid;
mod vec2;

use crate::{Arena, StepRate};
use boundary::{Boundary, Part};
use contacts::{Contact, Other};
use grid::Grid;
use vec2::Vec2;

/// Balls this close, in pixels, already touch. Keeps the contacts of resting balls alive.
const CONTACT_MARGIN: f32 = 0.3;

/// Center of the circle in the video.
const ORIGIN: Vec2 = Vec2::new(Arena::STANDARD.center[0], Arena::STANDARD.center[1]);

/// Straight solid bar with round ends that moves on a given path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arm {
    /// Centers of the two round ends in video pixels. The arm reaches half of its thickness
    /// further.
    pub ends: [[f32; 2]; 2],
    /// Full width.
    pub thickness: f32,
}

/// Everything that is fixed during a run.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldSettings {
    /// Pixels per second squared, downwards.
    pub gravity: f32,
    /// Share of the speed kept after a bounce, 0.0..=1.0.
    pub bounce: f32,
    /// Limit for the speed of a ball in pixels per second.
    pub max_speed: f32,
    /// The world never holds more balls.
    pub max_balls: u32,
    /// Radius of all balls.
    pub ball_radius: f32,
    /// Radius of the solid disc in the middle, 0 for none.
    pub hub_radius: f32,
    /// Height in the video of a flat floor, below which the circle is solid. It has to be below the
    /// center.
    pub floor: Option<f32>,
}

impl WorldSettings {
    /// Slowest rate at which the fastest ball moves at most 0.8 of its radius per step.
    pub fn step_rate(&self) -> StepRate {
        StepRate::ALL
            .into_iter()
            .find(|rate| self.max_speed * rate.dt() <= 0.8 * self.ball_radius)
            .unwrap_or(StepRate::Hz1920)
    }
}

/// A ball that hit something it did not touch in the step before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// Index of the ball.
    pub ball: u32,
    /// What it hit.
    pub obstacle: Obstacle,
    /// Point of contact in video pixels.
    pub position: [f32; 2],
    /// Speed at which the two approached each other, before the bounce. Always above
    /// [`World::rest_speed`].
    pub speed: f32,
}

/// What a ball hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// The outer circle.
    Wall,
    /// The disc in the middle.
    Hub,
    /// The flat floor.
    Floor,
    /// The arm with this index.
    Arm(u32),
    /// The ball with this index. The impact is reported for one of the two only.
    Ball(u32),
}

/// Balls, arms and circle in motion.
///
/// The same settings and the same calls give exactly the same result. Balls are numbered in the
/// order in which they were added and are never removed.
pub struct World {
    settings: WorldSettings,
    rate: StepRate,
    rest_speed: f32,
    tick: u64,
    boundary: Boundary,
    /// Relative to the center of the circle, like everything internal.
    places: Vec<Vec2>,
    velocities: Vec<Vec2>,
    /// Balls that are taken out for a while.
    held: Vec<bool>,
    impacts: Vec<Impact>,

    // Working memory, kept so that a step does not allocate.
    grid: Grid,
    starts: Vec<Vec2>,
    near_arms: NearArms,
    contacts: Contacts,
    old_contacts: Contacts,
    old_velocities: Vec<Vec2>,
}

/// Arms that each ball can meet during the step.
struct NearArms {
    list: Vec<u32>,
    /// End of the part of the list that belongs to each ball.
    ends: Vec<u32>,
}

impl NearArms {
    fn of(&self, ball: usize) -> &[u32] {
        let start = match ball {
            0 => 0,
            _ => self.ends[ball - 1],
        };
        &self.list[start as usize..self.ends[ball] as usize]
    }
}

/// Contacts grouped by their first ball.
struct Contacts {
    list: Vec<Contact>,
    /// Contacts between balls stop here, so that the list never grows.
    ball_limit: usize,
    /// Part of the list that belongs to each ball.
    ranges: Vec<(u32, u32)>,
}

impl Contacts {
    fn new(max_balls: usize, arms: usize) -> Self {
        // Discs of equal size have six neighbors, so there are three pairs per ball. The rest is
        // for overlapping balls. When even more overlap, some pairs have to wait for a later step.
        let ball_limit = 8 * max_balls + 64;
        Self {
            // Every ball could touch every solid part.
            list: Vec::with_capacity(ball_limit + (3 + arms) * max_balls),
            ball_limit,
            ranges: Vec::with_capacity(max_balls),
        }
    }

    fn of(&self, ball: u32) -> &[Contact] {
        match self.ranges.get(ball as usize) {
            Some(&(start, end)) => &self.list[start as usize..end as usize],
            None => &[],
        }
    }

    /// Push of the same contact, if there is one.
    fn push(&self, ball: u32, other: Other) -> Option<f32> {
        let find = |ball, other| {
            let mut contacts = self.of(ball).iter();
            contacts.find(|contact| contact.other == other)
        };
        let found = find(ball, other).or_else(|| match other {
            Other::Ball(other) => find(other, Other::Ball(ball)),
            Other::Part(_) => None,
        });
        found.map(|contact| contact.push)
    }
}

impl World {
    /// A circle with these arms and no balls.
    pub fn new(settings: WorldSettings, arms: &[Arm]) -> Self {
        let rate = settings.step_rate();
        let max_balls = settings.max_balls as usize;
        let radius = Arena::STANDARD.radius;
        Self {
            rate,
            // What gravity adds within a few steps, plus a hop too small to be seen.
            rest_speed: 10.0 + 3.0 * settings.gravity * rate.dt(),
            tick: 0,
            boundary: Boundary::new(
                radius,
                settings.hub_radius,
                settings.floor,
                arms,
                settings.ball_radius,
                settings.max_speed,
                rate.dt(),
            ),
            places: Vec::with_capacity(max_balls),
            velocities: Vec::with_capacity(max_balls),
            held: Vec::with_capacity(max_balls),
            impacts: Vec::with_capacity(max_balls),
            grid: Grid::new(
                radius,
                2.0 * settings.ball_radius + CONTACT_MARGIN,
                max_balls,
            ),
            starts: Vec::with_capacity(max_balls),
            near_arms: NearArms {
                list: Vec::with_capacity(max_balls * arms.len()),
                ends: Vec::with_capacity(max_balls),
            },
            contacts: Contacts::new(max_balls, arms.len()),
            old_contacts: Contacts::new(max_balls, arms.len()),
            old_velocities: Vec::with_capacity(max_balls),
            settings,
        }
    }

    /// The settings the world was made with.
    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }

    /// Steps per simulated second.
    pub fn step_rate(&self) -> StepRate {
        self.rate
    }

    /// Number of steps done.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Simulated seconds.
    pub fn time(&self) -> f64 {
        self.tick as f64 / f64::from(self.rate.hz())
    }

    /// Number of balls.
    pub fn len(&self) -> usize {
        self.places.len()
    }

    /// Whether there are no balls.
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Adds a ball, at the nearest place that is not outside or inside of an arm. It may overlap
    /// other balls; these then glide apart. Returns whether there was room for one more.
    pub fn add_ball(&mut self, center: [f32; 2], velocity: [f32; 2]) -> bool {
        assert!(
            center.into_iter().chain(velocity).all(f32::is_finite),
            "a ball needs a real place and speed"
        );
        if self.len() >= self.settings.max_balls as usize {
            return false;
        }
        let place = Vec2::from(center) - ORIGIN;
        self.places.push(self.boundary.free_place(place));
        self.velocities
            .push(Vec2::from(velocity).clamp_length(self.settings.max_speed));
        self.held.push(false);
        true
    }

    /// Takes a ball out of the physics: it stays where it is, and everything passes through it. It
    /// still counts for [`len`](Self::len) and `max_balls`.
    ///
    /// Arms may only close completely when the balls between them are held.
    pub fn hold(&mut self, ball: usize) {
        self.held[ball] = true;
        self.velocities[ball] = Vec2::ZERO;
    }

    /// Puts a held ball back, like a new one from [`add_ball`](Self::add_ball).
    pub fn release(&mut self, ball: usize, center: [f32; 2], velocity: [f32; 2]) {
        assert!(center.into_iter().all(f32::is_finite));
        self.places[ball] = self.boundary.free_place(Vec2::from(center) - ORIGIN);
        self.set_velocity(ball, velocity);
        self.held[ball] = false;
    }

    /// Whether a ball is taken out of the physics.
    pub fn is_held(&self, ball: usize) -> bool {
        self.held[ball]
    }

    /// Center of a ball in video pixels.
    pub fn center(&self, ball: usize) -> [f32; 2] {
        (self.places[ball] + ORIGIN).into()
    }

    /// Velocity of a ball.
    pub fn velocity(&self, ball: usize) -> [f32; 2] {
        self.velocities[ball].into()
    }

    /// Changes the velocity of a ball, limited to the highest speed.
    pub fn set_velocity(&mut self, ball: usize, velocity: [f32; 2]) {
        assert!(velocity.into_iter().all(f32::is_finite));
        self.velocities[ball] = Vec2::from(velocity).clamp_length(self.settings.max_speed);
    }

    /// Impacts of the last step. Balls that lie or slide on something do not appear here.
    pub fn impacts(&self) -> &[Impact] {
        &self.impacts
    }

    /// Balls that touched an arm in the last step, as pairs of ball and arm, also when they only
    /// lie on it. A ball between two arms appears twice.
    pub fn arm_contacts(&self) -> impl Iterator<Item = (u32, u32)> {
        self.contacts
            .list
            .iter()
            .filter_map(|contact| match contact.other {
                Other::Part(Part::Arm(arm)) => Some((contact.ball, arm)),
                _ => None,
            })
    }

    /// Pairs of balls that overlap after the last step, with the overlap as a share of their
    /// diameter. Balls that were added since are missing.
    pub fn overlaps(&self) -> impl Iterator<Item = (u32, u32, f32)> {
        let diameter = 2.0 * self.settings.ball_radius;
        self.contacts.list.iter().filter_map(move |contact| {
            let Other::Ball(other) = contact.other else {
                return None;
            };
            let offset = self.places[other as usize] - self.places[contact.ball as usize];
            let squared = offset.length_squared();
            (squared < diameter * diameter)
                .then(|| (contact.ball, other, 1.0 - squared.sqrt() / diameter))
        })
    }

    /// Slower contacts do not bounce and are no impacts.
    pub fn rest_speed(&self) -> f32 {
        self.rest_speed
    }

    /// Number that depends on every bit of the state, to compare two runs.
    pub fn digest(&self) -> u64 {
        let balls = self.places.iter().chain(&self.velocities);
        let numbers = balls.flat_map(|v| [v.x, v.y]);
        // FNV-1a, on whole numbers instead of bytes.
        numbers
            .map(|number| u64::from(number.to_bits()))
            .chain(self.held.iter().map(|&held| u64::from(held)))
            .chain([self.tick])
            .fold(0xcbf2_9ce4_8422_2325, |hash, bits| {
                (hash ^ bits).wrapping_mul(0x0100_0000_01b3)
            })
    }

    /// Advances everything by one step, at whose end the arms are at the given places. They are
    /// given in the same order as in [`new`](Self::new).
    ///
    /// The arms push the balls with the speed that follows from their old and new places, so they
    /// have to move smoothly.
    pub fn step(&mut self, arms: &[Arm]) {
        self.tick += 1;
        self.boundary.move_arms(arms);
        self.move_freely();
        self.find_contacts();
        self.compare_contacts();
        self.solve_velocities();
        self.solve_places();
        self.boundary.finish_step();
    }

    /// Moves the balls as if nothing was in the way. Exact for constant gravity.
    fn move_freely(&mut self) {
        let dt = self.rate.dt();
        let half_gravity = Vec2::new(0.0, 0.5 * self.settings.gravity * dt);
        self.starts.clear();
        self.starts.extend_from_slice(&self.places);
        self.near_arms.list.clear();
        self.near_arms.ends.clear();
        for (&place, &held) in self.places.iter().zip(&self.held) {
            if !held {
                self.boundary
                    .find_near_arms(place, &mut self.near_arms.list);
            }
            self.near_arms.ends.push(self.near_arms.list.len() as u32);
        }
        let balls = self.places.iter_mut().zip(&mut self.velocities);
        for ((place, velocity), _) in balls.zip(&self.held).filter(|(_, held)| !**held) {
            let middle = (*velocity + half_gravity).clamp_length(self.settings.max_speed);
            *place += middle * dt;
            *velocity = middle + half_gravity;
        }
    }

    fn solve_velocities(&mut self) {
        let contacts = &mut self.contacts.list;
        contacts::bounce(
            contacts,
            &mut self.velocities,
            self.settings.bounce,
            self.settings.gravity,
            self.rest_speed,
        );
        self.old_velocities.clear();
        self.old_velocities.extend_from_slice(&self.velocities);
        contacts::rest(contacts, &mut self.velocities);
        // These pushes act during the whole step, like gravity, so they move the balls as well.
        // A resting ball thus stays exactly where it is.
        let half_step = 0.5 * self.rate.dt();
        for ((place, velocity), &old) in self
            .places
            .iter_mut()
            .zip(&mut self.velocities)
            .zip(&self.old_velocities)
        {
            *place += (*velocity - old) * half_step;
            *velocity = velocity.clamp_length(self.settings.max_speed);
        }
    }

    fn solve_places(&mut self) {
        const PASSES: usize = 2;
        let reach = self.boundary.reach();
        for pass in 0..PASSES {
            contacts::separate(
                &self.contacts.list,
                &mut self.places,
                self.settings.ball_radius,
                pass % 2 == 1,
            );
            // Last, because circle and arms are more important than other balls.
            for (ball, (place, &start)) in self.places.iter_mut().zip(&self.starts).enumerate() {
                if self.held[ball] {
                    continue;
                }
                let near = start + (*place - start).clamp_length(reach);
                *place = self.boundary.confine(self.near_arms.of(ball), start, near);
            }
        }
    }

    /// Lists everything that touches now.
    fn find_contacts(&mut self) {
        std::mem::swap(&mut self.contacts, &mut self.old_contacts);
        self.contacts.list.clear();
        self.contacts.ranges.clear();
        self.contacts.ranges.resize(self.places.len(), (0, 0));

        let reach = 2.0 * self.settings.ball_radius + CONTACT_MARGIN;
        self.grid.rebuild(&self.places, &self.held, reach);
        for slot in 0..self.grid.members().len() {
            let member = self.grid.members()[slot];
            let (ball, place) = (member.ball, member.position);
            let first = self.contacts.list.len() as u32;

            self.touch_parts(ball, place);
            for other in self.grid.neighbors(slot) {
                let offset = other.position - place;
                let squared = offset.length_squared();
                if squared >= reach * reach || self.contacts.list.len() >= self.contacts.ball_limit
                {
                    continue;
                }
                let distance = squared.sqrt();
                self.contacts.list.push(Contact {
                    ball,
                    other: Other::Ball(other.ball),
                    normal: contacts::direction(ball, other.ball, offset, distance),
                    depth: 2.0 * self.settings.ball_radius - distance,
                    part_speed: 0.0,
                    allowed_speed: 0.0,
                    push: 0.0,
                });
            }
            self.contacts.ranges[ball as usize] = (first, self.contacts.list.len() as u32);
        }
    }

    /// Contacts of a ball with circle, hub and arms.
    fn touch_parts(&mut self, ball: u32, place: Vec2) {
        let start = self.starts[ball as usize];
        let arms = self.near_arms.of(ball as usize);
        let parts = [Part::Wall, Part::Hub, Part::Floor].into_iter();
        for part in parts.chain(arms.iter().map(|&arm| Part::Arm(arm))) {
            let Some(touch) = self.boundary.touch(part, start, place, CONTACT_MARGIN) else {
                continue;
            };
            self.contacts.list.push(Contact {
                ball,
                other: Other::Part(part),
                normal: touch.normal,
                depth: touch.depth,
                part_speed: touch.speed,
                allowed_speed: 0.0,
                push: 0.0,
            });
        }
    }

    /// Compares the contacts with those of the step before. The same contact goes on with the
    /// push it had. Any other is new and may be an impact.
    fn compare_contacts(&mut self) {
        self.impacts.clear();
        for contact in &mut self.contacts.list {
            contact.allowed_speed = (-contact.depth).max(0.0) * self.rate.hz() as f32;
            if let Some(push) = self.old_contacts.push(contact.ball, contact.other) {
                contact.push = push;
                continue;
            }
            let speed = contact.approach(&self.velocities);
            if speed <= self.rest_speed {
                continue;
            }
            let (obstacle, overlap) = match contact.other {
                Other::Ball(other) => (Obstacle::Ball(other), contact.depth / 2.0),
                Other::Part(Part::Wall) => (Obstacle::Wall, contact.depth),
                Other::Part(Part::Hub) => (Obstacle::Hub, contact.depth),
                Other::Part(Part::Floor) => (Obstacle::Floor, contact.depth),
                Other::Part(Part::Arm(arm)) => (Obstacle::Arm(arm), contact.depth),
            };
            let place = self.places[contact.ball as usize];
            let position = place + contact.normal * (self.settings.ball_radius - overlap);
            self.impacts.push(Impact {
                ball: contact.ball,
                obstacle,
                position: (position + ORIGIN).into(),
                speed,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_needs_no_new_memory() {
        let settings = WorldSettings {
            gravity: 3000.0,
            bounce: 0.5,
            max_speed: 1600.0,
            max_balls: 300,
            ball_radius: 9.0,
            hub_radius: 36.0,
            floor: None,
        };
        let arms = |time: f32| {
            [0.0, 2.0, 4.0].map(|start: f32| {
                let (sin, cos) = (start + time).sin_cos();
                Arm {
                    ends: [ORIGIN.into(), (ORIGIN + Vec2::new(cos, sin) * 340.0).into()],
                    thickness: 16.0,
                }
            })
        };
        let mut world = World::new(settings, &arms(0.0));
        let capacities = |world: &World| {
            [
                world.places.capacity(),
                world.velocities.capacity(),
                world.impacts.capacity(),
                world.grid.capacity(),
                world.starts.capacity(),
                world.near_arms.list.capacity(),
                world.near_arms.ends.capacity(),
                world.contacts.list.capacity() + world.old_contacts.list.capacity(),
                world.contacts.ranges.capacity() + world.old_contacts.ranges.capacity(),
                world.old_velocities.capacity(),
            ]
        };
        let before = capacities(&world);
        for tick in 1..=1000u16 {
            // All balls start in a small area.
            let offset = f32::from(tick);
            world.add_ball(
                [540.0 + offset * 0.6 - 90.0, 1000.0 + offset % 90.0],
                [0.0, 0.0],
            );
            world.step(&arms(f32::from(tick) / 240.0));
        }
        assert_eq!(world.len(), 300);
        assert_eq!(capacities(&world), before);
    }
}
