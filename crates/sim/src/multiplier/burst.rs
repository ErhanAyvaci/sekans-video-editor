use std::f32::consts::TAU;

use crate::Arena;

use super::random::Random;

/// Balls that fly freely after the burst. Circle, arms, other balls and the speed limit of the
/// game do not matter any more.
pub(super) struct Burst {
    gravity: f32,
    places: Vec<[f32; 2]>,
    velocities: Vec<[f32; 2]>,
}

impl Burst {
    /// Speed of a ball at the center, in pixels per second. Enough to reach every edge of the
    /// video before it ends.
    const SPEED: f32 = 600.0;
    /// Additional speed per pixel from the center. Outer balls are faster, so the balls move apart
    /// instead of overtaking each other.
    const SPREAD: f32 = 3.0;
    /// Speed across, as a share of the speed outwards. The same for all balls, so they fly off
    /// in a common swirl.
    const SWIRL: f32 = 0.3;
    /// Waves around the circle that are faster and slower in turn, as pairs of their number and
    /// their share of the speed. Neighbors stay together, so this does not mix the balls.
    const WAVES: [(f32, f32); 2] = [(3.0, 0.18), (5.0, 0.1)];
    /// Random part of the speed of each ball, as a share.
    const JITTER: f32 = 0.025;
    /// Strongest gravity after the burst, in pixels per second squared. With more, the slow balls
    /// from the middle would turn around in the picture and rain down again.
    const MOST_GRAVITY: f32 = 200.0;

    pub fn new(places: Vec<[f32; 2]>, gravity: f32, random: &mut Random) -> Self {
        let [x, y] = Arena::STANDARD.center;
        let waves = Self::WAVES.map(|(number, share)| (number, share, random.between(0.0, TAU)));
        let velocities = places
            .iter()
            .map(|place| {
                let offset = [place[0] - x, place[1] - y];
                let distance = offset[0].hypot(offset[1]);
                let [dx, dy] = if distance > 1.0 {
                    offset.map(|value| value / distance)
                } else {
                    random.direction()
                };
                let angle = dy.atan2(dx);
                let swell =
                    waves.map(|(number, share, start)| share * (number * angle + start).sin());
                let speed = (Self::SPEED + Self::SPREAD * distance) * (1.0 + swell[0] + swell[1]);
                let [jitter_x, jitter_y] = random.in_disc(Self::JITTER);
                [
                    speed * (dx - Self::SWIRL * dy + jitter_x),
                    speed * (dy + Self::SWIRL * dx + jitter_y),
                ]
            })
            .collect();
        Self {
            gravity: gravity.min(Self::MOST_GRAVITY),
            places,
            velocities,
        }
    }

    pub fn step(&mut self, dt: f32) {
        for (place, velocity) in self.places.iter_mut().zip(&mut self.velocities) {
            place[0] += velocity[0] * dt;
            place[1] += (velocity[1] + 0.5 * self.gravity * dt) * dt;
            velocity[1] += self.gravity * dt;
        }
    }

    pub fn places(&self) -> &[[f32; 2]] {
        &self.places
    }
}
