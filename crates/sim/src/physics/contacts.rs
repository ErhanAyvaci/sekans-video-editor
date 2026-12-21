use super::boundary::Part;
use super::vec2::Vec2;

/// Two touching bodies during one step.
#[derive(Debug, Clone, Copy)]
pub(super) struct Contact {
    pub ball: u32,
    pub other: Other,
    /// From the ball towards the other body.
    pub normal: Vec2,
    /// Overlap in pixels.
    pub depth: f32,
    /// Speed of a solid part along the normal.
    pub part_speed: f32,
    /// Approach speed that is harmless, because it only closes the distance during the next step.
    pub allowed_speed: f32,
    /// Push that keeps the resting bodies apart, as a change of speed.
    pub push: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Other {
    Ball(u32),
    Part(Part),
}

impl Contact {
    /// Speed at which the bodies approach each other.
    pub fn approach(&self, velocities: &[Vec2]) -> f32 {
        let own = velocities[self.ball as usize].dot(self.normal);
        match self.other {
            Other::Ball(other) => own - velocities[other as usize].dot(self.normal),
            Other::Part(_) => own - self.part_speed,
        }
    }

    /// Pushes the bodies apart.
    fn apply(&self, push: f32, velocities: &mut [Vec2]) {
        velocities[self.ball as usize] -= self.normal * push;
        if let Other::Ball(other) = self.other {
            velocities[other as usize] += self.normal * push;
        }
    }

    /// Push that changes the approach speed by 1.
    fn push_per_speed(&self) -> f32 {
        match self.other {
            // All balls have the same mass, so each takes half.
            Other::Ball(_) => 0.5,
            Other::Part(_) => 1.0,
        }
    }
}

/// Lets fast contacts bounce, one after the other. No single bounce adds energy, apart from what a
/// moving arm gives.
pub(super) fn bounce(
    contacts: &mut [Contact],
    velocities: &mut [Vec2],
    bounce: f32,
    gravity: f32,
    rest_speed: f32,
) {
    /// Lets an impact run through a few balls that touch each other.
    const PASSES: usize = 4;
    for _ in 0..PASSES {
        let mut calm = true;
        for contact in &mut *contacts {
            let approach = contact.approach(velocities);
            if approach <= rest_speed {
                continue;
            }
            calm = false;
            let leave = match contact.other {
                Other::Ball(_) => approach,
                Other::Part(_) => {
                    // The ball is put back to the surface, so it has to leave with the speed it
                    // had there. Otherwise every bounce on the ground would add energy.
                    let gained = 2.0 * gravity * contact.normal.y * contact.depth.max(0.0);
                    contact.depth = 0.0;
                    (approach * approach - gained).max(0.0).sqrt()
                }
            };
            let push = (approach + bounce * leave) * contact.push_per_speed();
            contact.apply(push, velocities);
        }
        if calm {
            break;
        }
    }
}

/// Stops the remaining approach, so that piles carry their weight.
///
/// `push` of the contacts holds the result of the step before. Starting from there, deep piles
/// need only a few passes per step.
pub(super) fn rest(contacts: &mut [Contact], velocities: &mut [Vec2]) {
    const PASSES: usize = 4;
    for contact in contacts.iter() {
        contact.apply(contact.push, velocities);
    }
    let mut pass = |contact: &mut Contact| {
        let excess = contact.approach(velocities) - contact.allowed_speed;
        let push = (contact.push + excess * contact.push_per_speed()).max(0.0);
        contact.apply(push - contact.push, velocities);
        contact.push = push;
    };
    // Both directions in turn, so that no side is preferred.
    for number in 0..PASSES {
        if number % 2 == 0 {
            contacts.iter_mut().for_each(&mut pass);
        } else {
            contacts.iter_mut().rev().for_each(&mut pass);
        }
    }
}

/// Moves overlapping balls apart without changing their speed.
pub(super) fn separate(contacts: &[Contact], places: &mut [Vec2], ball_radius: f32, reverse: bool) {
    // Taking out all of the overlap at once would lift piles again and again, which keeps them
    // moving. An overlap of 1% of the diameter is invisible and stays.
    const STIFFNESS: f32 = 0.4;
    let diameter = 2.0 * ball_radius * 0.99;
    // Balls that start inside of each other glide apart instead of jumping.
    let longest = 0.25 * ball_radius;
    let mut pass = |contact: &Contact| {
        let Other::Ball(other) = contact.other else {
            return;
        };
        let (ball, other) = (contact.ball as usize, other as usize);
        let offset = places[other] - places[ball];
        let squared = offset.length_squared();
        if squared >= diameter * diameter {
            return;
        }
        let distance = squared.sqrt();
        let normal = if distance > SAME_PLACE {
            offset * (1.0 / distance)
        } else {
            contact.normal
        };
        let shift = normal * ((diameter - distance) * STIFFNESS / 2.0).min(longest);
        places[ball] -= shift;
        places[other] += shift;
    };
    if reverse {
        contacts.iter().rev().for_each(&mut pass);
    } else {
        contacts.iter().for_each(&mut pass);
    }
}

/// Below this distance the direction between two balls is meaningless.
const SAME_PLACE: f32 = 1e-4;

/// Direction from one ball to another.
pub(super) fn direction(ball: u32, other: u32, offset: Vec2, distance: f32) -> Vec2 {
    if distance > SAME_PLACE {
        return offset * (1.0 / distance);
    }
    // Any fixed choice works. This one sends several balls at one place in different directions.
    let (low, high) = (ball.min(other), ball.max(other));
    let angle = (low % 1000 * 7 + high % 1000) as f32 * 2.399_963;
    let normal = Vec2::new(angle.cos(), angle.sin());
    if ball == low { normal } else { -normal }
}
