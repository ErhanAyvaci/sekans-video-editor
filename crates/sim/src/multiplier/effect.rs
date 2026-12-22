use crate::{Ball, StepRate};

use super::mouth::Mouth;

/// What is visible of a ball besides its place. It never changes the size in the physics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Effect {
    None,
    /// Stuck between two arms and taken out of the physics.
    Held(Held),
    /// Back from between the arms, or newly born there.
    Growing {
        /// Step in which it started.
        since: u64,
        /// Size at the start.
        from: f32,
        seconds: f32,
    },
}

/// A ball between two arms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Held {
    /// Step in which it was caught.
    pub since: u64,
    pub center: [f32; 2],
    /// Where the arms meet on it.
    pub middle: [f32; 2],
    /// Meeting of the arms that caught it, and its place there.
    pub meeting: u32,
    pub along: f32,
    /// It was caught because of the crowd, before the arms were close.
    pub is_early: bool,
    /// Shows it as a balloon instead of pressing it flat.
    pub swells: bool,
}

impl Effect {
    /// Seconds until a balloon has its full size.
    pub const SWELLING: f32 = 0.35;
    /// Size of a full balloon.
    const SWOLLEN: f32 = 1.8;
    /// Seconds in which a ball becomes flat that has no arm next to it.
    const FLATTENING: f32 = 0.15;

    /// Comes out of the arms, small at first.
    pub fn emerge(tick: u64) -> Self {
        Self::Growing {
            since: tick,
            from: 0.2,
            seconds: 0.3,
        }
    }

    /// Remains of a balloon that burst.
    pub fn pop(tick: u64) -> Self {
        Self::Growing {
            since: tick,
            from: 0.7,
            seconds: 0.12,
        }
    }

    /// Changes the look of a ball. `closing` is the space between two arms that are about to meet.
    pub fn apply(
        &self,
        ball: &mut Ball,
        radius: f32,
        closing: Option<&Mouth>,
        tick: u64,
        rate: StepRate,
    ) {
        match *self {
            Self::None => {}
            Self::Growing {
                since,
                from,
                seconds,
            } => {
                let done = smooth(age(since, tick, rate) / seconds);
                ball.scale = from + (1.0 - from) * done;
                ball.glow = 1.0 - done;
            }
            Self::Held(held) => {
                let age = age(held.since, tick, rate);
                let mouth = closing.filter(|mouth| mouth.number == held.meeting);
                // Once the arms have met, the ball is gone until it comes out again.
                let width = mouth.map_or(0.0, |mouth| mouth.width(held.along));
                let closed = 1.0 - (width / (2.0 * radius)).clamp(0.0, 1.0);
                ball.center = [0, 1].map(|axis| {
                    held.center[axis] + (held.middle[axis] - held.center[axis]) * closed
                });
                if held.swells {
                    let done = smooth(age / Self::SWELLING);
                    ball.scale = 1.0 + (Self::SWOLLEN - 1.0) * done;
                    ball.glow = done;
                } else {
                    let flat = if held.is_early {
                        closed.max((age / Self::FLATTENING).min(1.0))
                    } else {
                        closed
                    };
                    ball.scale = if flat < 1.0 { 1.0 } else { 0.0 };
                    ball.squash = flat;
                    ball.squash_direction = Mouth::ACROSS;
                    ball.glow = smooth(1.5 * flat);
                }
            }
        }
    }
}

/// Seconds since a step.
fn age(since: u64, tick: u64, rate: StepRate) -> f32 {
    (tick - since) as f32 * rate.dt()
}

/// From 0 to 1 without a sudden start or end.
fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}
