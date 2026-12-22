//! Helpers for the physics tests. Not every test file uses all of them.
#![allow(dead_code)]

use std::f32::consts::{PI, TAU};

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};
use sekans_sim::Arena;
use sekans_sim::physics::{Arm, World, WorldSettings};

/// Settings like the defaults of the game.
pub const NORMAL: WorldSettings = WorldSettings {
    gravity: 900.0,
    bounce: 0.9,
    max_speed: 1600.0,
    max_balls: 1000,
    ball_radius: 9.0,
    hub_radius: 36.0,
    floor: None,
};

/// Every setting at its wildest.
pub const WILD: WorldSettings = WorldSettings {
    gravity: 3000.0,
    bounce: 1.0,
    max_speed: 2500.0,
    ..NORMAL
};

/// Only the circle.
pub const NO_ARMS: Motion = Motion::Turning {
    count: 0,
    speed: 0.0,
    length: 0.0,
    thickness: 0.0,
};

pub const TURNING: Motion = Motion::Turning {
    count: 6,
    speed: 0.8,
    length: 340.0,
    thickness: 16.0,
};

/// Closes so far that no ball fits next to the center any more.
pub const SCISSORS: Motion = Motion::Scissors {
    length: 340.0,
    thickness: 16.0,
    least: PI / 30.0,
    period: 2.0,
};

/// Needs a world without a hub, which would be in the way.
pub const PRESS: Motion = Motion::Press {
    half_length: 220.0,
    thickness: 16.0,
    gap: 40.0,
    period: 2.0,
};

/// Ways in which the arms move.
#[derive(Debug, Clone, Copy)]
pub enum Motion {
    /// Arms from the center, turning together. `length` is the center of the round tip.
    Turning {
        count: u32,
        speed: f32,
        length: f32,
        thickness: f32,
    },
    /// Two arms from the center that open and close below it. `least` is the angle that stays.
    Scissors {
        length: f32,
        thickness: f32,
        least: f32,
        period: f32,
    },
    /// Two upright arms that meet in the middle. `gap` stays between their middle lines.
    Press {
        half_length: f32,
        thickness: f32,
        gap: f32,
        period: f32,
    },
}

impl Motion {
    pub fn arms(self, time: f64) -> Vec<Arm> {
        let [x, y] = Arena::STANDARD.center;
        let from_center = |angle: f32, length: f32, thickness| Arm {
            ends: [[x, y], [x + length * angle.cos(), y + length * angle.sin()]],
            thickness,
        };
        // 1 is open, 0 is closed.
        let opening = |period: f32| {
            let phase = (time / f64::from(period)).fract() as f32;
            0.5 + 0.5 * (phase * TAU).cos()
        };
        match self {
            Self::Turning {
                count,
                speed,
                length,
                thickness,
            } => {
                let angle = (f64::from(speed) * time).rem_euclid(f64::from(TAU)) as f32;
                (0..count)
                    .map(|arm| {
                        from_center(angle + TAU * arm as f32 / count as f32, length, thickness)
                    })
                    .collect()
            }
            Self::Scissors {
                length,
                thickness,
                least,
                period,
            } => {
                let half = (least + (PI - least) * opening(period)) / 2.0;
                [-half, half]
                    .map(|side| from_center(PI / 2.0 + side, length, thickness))
                    .to_vec()
            }
            Self::Press {
                half_length,
                thickness,
                gap,
                period,
            } => {
                // Open, the ends still leave room for a ball at the circle.
                let reach = Arena::STANDARD.radius - thickness / 2.0 - 40.0;
                let widest = (reach * reach - half_length * half_length).sqrt();
                let offset = gap / 2.0 + (widest - gap / 2.0) * opening(period);
                [offset, -offset]
                    .map(|offset| Arm {
                        ends: [[x + offset, y - half_length], [x + offset, y + half_length]],
                        thickness,
                    })
                    .to_vec()
            }
        }
    }
}

/// A world together with the motion of its arms.
pub struct Scene {
    pub world: World,
    pub motion: Motion,
}

impl Scene {
    pub fn new(settings: WorldSettings, motion: Motion) -> Self {
        Self {
            world: World::new(settings, &motion.arms(0.0)),
            motion,
        }
    }

    pub fn arms(&self) -> Vec<Arm> {
        self.motion.arms(self.world.time())
    }

    pub fn step(&mut self) {
        let hz = f64::from(self.world.step_rate().hz());
        let time = (self.world.tick() + 1) as f64 / hz;
        self.world.step(&self.motion.arms(time));
    }

    pub fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * self.world.step_rate().hz() as f32) as u32 {
            self.step();
        }
    }

    /// Adds balls at random places with up to `speed` in both directions.
    pub fn scatter(&mut self, count: usize, speed: f32, seed: u64) {
        let mut random = ChaCha8Rng::seed_from_u64(seed);
        let mut number = || random.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let Arena { center, radius } = Arena::STANDARD;
        while self.world.len() < count {
            let (x, y) = (number(), number());
            if x * x + y * y <= 1.0 {
                let place = [center[0] + x * radius, center[1] + y * radius];
                let velocity = [number() * speed, number() * speed];
                assert!(self.world.add_ball(place, velocity));
            }
        }
    }
}

/// Arm as seen by the tests, computed independently of the solver.
#[derive(Clone, Copy)]
struct Bar {
    from: [f32; 2],
    direction: [f32; 2],
    length: f32,
    half: f32,
    /// Farthest that an end goes.
    ends: [f32; 2],
}

impl Bar {
    fn new(arm: &Arm) -> Self {
        let [from, to] = arm.ends;
        let (x, y) = (to[0] - from[0], to[1] - from[1]);
        let length = x.hypot(y);
        let center = Arena::STANDARD.center;
        Self {
            from,
            direction: [x / length, y / length],
            length,
            half: arm.thickness / 2.0,
            ends: arm
                .ends
                .map(|end| (end[0] - center[0]).hypot(end[1] - center[1])),
        }
    }

    /// Along the arm and beside it.
    fn local(&self, place: [f32; 2]) -> [f32; 2] {
        let (x, y) = (place[0] - self.from[0], place[1] - self.from[1]);
        let [dx, dy] = self.direction;
        [dx * x + dy * y, dx * y - dy * x]
    }
}

/// Checks after every step what must never happen.
pub struct Watch {
    settings: WorldSettings,
    /// Whether the arms always leave enough room to push every ball out of the way.
    roomy: bool,
    bars: Vec<Bar>,
    centers: Vec<[f32; 2]>,
}

impl Watch {
    pub fn new(scene: &Scene, settings: &WorldSettings, roomy: bool) -> Self {
        let bars: Vec<_> = scene.arms().iter().map(Bar::new).collect();
        let centers: Vec<_> = (0..scene.world.len())
            .map(|ball| scene.world.center(ball))
            .collect();
        Self {
            settings: settings.clone(),
            roomy,
            bars,
            centers,
        }
    }

    pub fn check(&mut self, scene: &Scene) {
        /// Pixels, for rounding.
        const TOLERANCE: f32 = 0.02;
        let Scene { world, .. } = scene;
        let radius = self.settings.ball_radius;
        let dt = world.step_rate().dt();
        let [x, y] = Arena::STANDARD.center;

        let mut arm_way = 0f32;
        let bars: Vec<_> = scene.arms().iter().map(Bar::new).collect();
        for (old, new) in self.bars.iter().zip(&bars) {
            let end = |bar: &Bar, axis: usize| bar.from[axis] + bar.direction[axis] * bar.length;
            arm_way = arm_way
                .max((new.from[0] - old.from[0]).hypot(new.from[1] - old.from[1]))
                .max((end(new, 0) - end(old, 0)).hypot(end(new, 1) - end(old, 1)));
        }
        // An arm can send a ball back by the way it came, and neighbors push as well.
        let longest = 2.0 * (self.settings.max_speed * dt + arm_way) + radius + TOLERANCE;

        // Farther from an arm than this, a ball can neither touch it nor have crossed it.
        let far = longest + arm_way + 40.0;

        for ball in 0..world.len() {
            let center = world.center(ball);
            let [vx, vy] = world.velocity(ball);
            assert!(vx.hypot(vy) <= self.settings.max_speed * 1.001);
            // Also fails for numbers that are none.
            let distance = (center[0] - x).hypot(center[1] - y);
            assert!(
                distance + radius <= Arena::STANDARD.radius + TOLERANCE,
                "ball {ball} left the circle: {distance}"
            );
            let old = self.centers[ball];
            let way = (center[0] - old[0]).hypot(center[1] - old[1]);
            assert!(way <= longest, "ball {ball} jumped by {way}");
            self.centers[ball] = center;
            if self.settings.hub_radius > 0.0 {
                assert!(distance >= self.settings.hub_radius + radius - TOLERANCE);
            }
            let [cx, cy] = center;
            for (arm, bar) in bars.iter().enumerate() {
                // Spelled out, because this runs a hundred million times without optimization.
                let beside =
                    bar.direction[0] * (cy - bar.from[1]) - bar.direction[1] * (cx - bar.from[0]);
                if beside > far || beside < -far {
                    continue;
                }
                let [along, _] = bar.local(center);
                let old = self.bars[arm].local(old);
                if self.roomy && beside.abs() < bar.half + radius - TOLERANCE {
                    let from_arm = beside.hypot(along - along.clamp(0.0, bar.length));
                    assert!(
                        from_arm >= bar.half + radius - TOLERANCE,
                        "ball {ball} is inside of arm {arm}: {from_arm}"
                    );
                }
                if (old[1] < 0.0) != (beside < 0.0) {
                    let share = old[1] / (old[1] - beside);
                    let crossing = old[0] + (along - old[0]) * share;
                    // Around the end there has to be room for the ball.
                    let room = |end: f32| {
                        end + bar.half + 2.0 * radius <= Arena::STANDARD.radius + TOLERANCE
                    };
                    assert!(
                        (crossing <= TOLERANCE && room(bar.ends[0]))
                            || (crossing >= bar.length - TOLERANCE && room(bar.ends[1])),
                        "ball {ball} went through arm {arm} at {crossing}"
                    );
                }
            }
        }
        self.bars = bars;
    }
}
