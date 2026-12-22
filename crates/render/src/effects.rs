use std::f32::consts::{PI, TAU};

use sekans_sim::{EventKind, Material, Shape, Snapshot, TimedEvent};

/// Upper limit of particles alive at once.
pub(crate) const MAX_PARTICLES: usize = MAX_HIT_PARTICLES + MAX_PRESS_PARTICLES + BURST_PARTICLES;
const MAX_HIT_PARTICLES: usize = 420;
/// Sparks of a press have their own share, or a crowded arena would leave none to them.
const MAX_PRESS_PARTICLES: usize = 60;
const BURST_PARTICLES: usize = 180;

/// Fraction of speed lost per second, as the exponent of the decay.
const DRAG: f32 = 5.0;
/// Pixels per second squared.
const GRAVITY: f32 = 500.0;

/// Particles that fly off when something happens.
///
/// They are decoration only: they have their own random numbers and never feed back into the
/// simulation. The state follows from the seed and the events alone, so skipping a drawing or
/// passing the events of several frames at once gives the same picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Effects {
    random: Random,
    particles: Vec<Particle>,
    /// How many of them come from a press.
    press_sparks: usize,
}

/// Selects the particle color of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tint {
    Wall,
    Blade,
    Ball,
    /// Struck from the hardened faces of a press.
    Press,
}

/// The path is a formula of the age, so nothing has to be stepped.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Particle {
    start: [f32; 2],
    velocity: [f32; 2],
    /// Simulated second.
    born: f64,
    lifetime: f32,
    size: f32,
    tint: Tint,
}

/// A particle at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spark {
    pub(crate) position: [f32; 2],
    /// Pixels per second.
    pub(crate) velocity: [f32; 2],
    pub(crate) size: f32,
    /// 1 at birth, 0 at the end.
    pub(crate) strength: f32,
    pub(crate) tint: Tint,
}

/// Particles thrown by one event.
struct Spray {
    count: f32,
    /// Middle and half width of the directions, in radians.
    direction: f32,
    half_angle: f32,
    /// Pixels per second of the fastest particle.
    speed: f32,
    lifetime: f32,
    size: f32,
    tint: Tint,
}

impl Effects {
    /// No particles yet. Use the seed of the config to get the same picture for the same video.
    pub fn new(seed: u64) -> Self {
        Self {
            random: Random(seed),
            particles: Vec::with_capacity(MAX_PARTICLES),
            press_sparks: 0,
        }
    }

    /// Starts over for a new run, like [`new`](Self::new).
    pub fn reset(&mut self, seed: u64) {
        self.random = Random(seed);
        self.particles.clear();
        self.press_sparks = 0;
    }

    /// Number of particles alive, for tests and diagnostics.
    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }

    /// Adds the particles of `events` and drops those that ended before `now`.
    ///
    /// Call it after every `Simulation::advance_frame`, or once after several, with all events
    /// since the last call and a snapshot taken after them.
    pub fn advance(&mut self, now: &Snapshot, events: &[TimedEvent]) {
        // A press keeps its direction during a whole run, so skipped frames make no difference.
        let face = now.parts.iter().find_map(|part| match part.shape {
            Shape::Bar { ends: [a, b], .. } if part.material == Material::Face => {
                Some([b[0] - a[0], b[1] - a[1]])
            }
            _ => None,
        });
        for TimedEvent { event, .. } in events {
            let born = seconds_at(event.tick, now);
            self.drop_ended(born);
            let intensity = event.intensity.clamp(0.0, 1.0);
            let inwards = [0, 1].map(|axis| now.arena.center[axis] - event.position[axis]);
            let spray = match event.kind {
                EventKind::WallHit => Spray {
                    count: 3.0 + 8.0 * intensity,
                    direction: inwards[1].atan2(inwards[0]),
                    half_angle: 1.2,
                    speed: 250.0 + 550.0 * intensity,
                    lifetime: 0.5,
                    size: 5.5,
                    tint: Tint::Wall,
                },
                EventKind::BladeHit => Spray {
                    count: 2.0 + 5.0 * intensity,
                    direction: 0.0,
                    half_angle: PI,
                    speed: 200.0 + 400.0 * intensity,
                    lifetime: 0.4,
                    size: 5.0,
                    tint: Tint::Blade,
                },
                EventKind::BallHit => Spray {
                    count: 2.5 * intensity,
                    direction: 0.0,
                    half_angle: PI,
                    speed: 150.0 + 300.0 * intensity,
                    lifetime: 0.3,
                    size: 4.0,
                    tint: Tint::Ball,
                },
                EventKind::Spawn => Spray {
                    count: 6.0,
                    direction: 0.0,
                    half_angle: PI,
                    speed: 350.0,
                    lifetime: 0.4,
                    size: 5.0,
                    tint: Tint::Ball,
                },
                // Out of the closing gap on the nearer side.
                EventKind::Squeeze if let Some([x, y]) = face => {
                    let side = if x * inwards[0] + y * inwards[1] > 0.0 {
                        -1.0
                    } else {
                        1.0
                    };
                    // Sideways ones fly up a little, or the table would hide them.
                    let lift = if x.abs() > y.abs() { 0.35 } else { 0.0 };
                    Spray {
                        count: 2.5,
                        direction: (side * y - lift * x.abs()).atan2(side * x),
                        half_angle: 0.3,
                        speed: 2600.0,
                        lifetime: 0.65,
                        size: 6.5,
                        tint: Tint::Press,
                    }
                }
                EventKind::Burst => {
                    self.burst(now.arena.center, born);
                    continue;
                }
                _ => continue,
            };
            self.hit(event.position, born, &spray);
        }
        self.drop_ended(now.sim_time);
    }

    /// The living particles as they look at `sim_time`.
    pub(crate) fn sparks(&self, sim_time: f64) -> impl Iterator<Item = Spark> {
        self.particles
            .iter()
            .filter(move |particle| particle.is_alive(sim_time))
            .map(move |particle| particle.at(sim_time))
    }

    fn hit(&mut self, position: [f32; 2], born: f64, spray: &Spray) {
        // Each hit throws fewer particles the more there are, so a crowded arena fades into a
        // steady shimmer instead of flickering at the limit.
        let (used, limit) = if spray.tint == Tint::Press {
            (self.press_sparks, MAX_PRESS_PARTICLES)
        } else {
            let others = self.particles.len() - self.press_sparks;
            (others, MAX_HIT_PARTICLES)
        };
        let free = 1.0 - used as f32 / limit as f32;
        let wanted = (spray.count * free.max(0.0) + self.random.unit()) as usize;
        let room = limit.saturating_sub(used);
        for _ in 0..wanted.min(room) {
            let angle = spray.direction + self.random.between(-1.0, 1.0) * spray.half_angle;
            let speed = spray.speed * self.random.between(0.25, 1.0);
            self.throw(position, born, angle, speed, spray);
        }
    }

    /// Sparks from the middle of the arena in every direction.
    fn burst(&mut self, center: [f32; 2], born: f64) {
        let spray = Spray {
            count: BURST_PARTICLES as f32,
            direction: 0.0,
            half_angle: PI,
            speed: 2600.0,
            lifetime: 1.1,
            size: 7.0,
            tint: Tint::Ball,
        };
        let room = MAX_PARTICLES.saturating_sub(self.particles.len());
        for index in 0..BURST_PARTICLES.min(room) {
            // Even spacing with some jitter leaves no gaps in the fan.
            let angle = TAU * (index as f32 + self.random.unit()) / BURST_PARTICLES as f32;
            let speed = spray.speed * self.random.between(0.3, 1.0);
            self.throw(center, born, angle, speed, &spray);
        }
    }

    fn throw(&mut self, start: [f32; 2], born: f64, angle: f32, speed: f32, spray: &Spray) {
        self.press_sparks += usize::from(spray.tint == Tint::Press);
        self.particles.push(Particle {
            start,
            velocity: [angle.cos() * speed, angle.sin() * speed],
            born,
            lifetime: spray.lifetime * self.random.between(0.5, 1.0),
            size: spray.size * self.random.between(0.6, 1.0),
            tint: spray.tint,
        });
    }

    fn drop_ended(&mut self, sim_time: f64) {
        let press_sparks = &mut self.press_sparks;
        self.particles.retain(|particle| {
            let is_alive = particle.is_alive(sim_time);
            *press_sparks -= usize::from(!is_alive && particle.tint == Tint::Press);
            is_alive
        });
    }
}

impl Particle {
    fn age(&self, sim_time: f64) -> f32 {
        (sim_time - self.born) as f32
    }

    fn is_alive(&self, sim_time: f64) -> bool {
        (0.0..self.lifetime).contains(&self.age(sim_time))
    }

    fn at(&self, sim_time: f64) -> Spark {
        let age = self.age(sim_time);
        let slowed = (-DRAG * age).exp();
        let travel = (1.0 - slowed) / DRAG;
        let [x, y] = self.start;
        let [vx, vy] = self.velocity;
        let left = 1.0 - age / self.lifetime;
        Spark {
            position: [x + vx * travel, y + vy * travel + 0.5 * GRAVITY * age * age],
            velocity: [vx * slowed, vy * slowed + GRAVITY * age],
            size: self.size * (0.4 + 0.6 * left),
            strength: left,
            tint: self.tint,
        }
    }
}

/// Simulated second of a physics step.
///
/// Goes through the whole number of steps per second, so every later snapshot of a run gives
/// exactly the same result.
fn seconds_at(tick: u64, now: &Snapshot) -> f64 {
    if now.tick == 0 || now.sim_time <= 0.0 {
        return now.sim_time;
    }
    let steps_per_second = (now.tick as f64 / now.sim_time).round();
    tick as f64 / steps_per_second
}

/// SplitMix64: tiny, fast and more than good enough for sparks.
#[derive(Debug, Clone, PartialEq)]
struct Random(u64);

impl Random {
    /// In 0.0..1.0.
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        bits ^= bits >> 31;
        // The 24 highest bits are what an f32 below 1 can hold.
        (bits >> 40) as f32 / (1u32 << 24) as f32
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}

#[cfg(test)]
mod tests {
    use sekans_sim::SimEvent;

    use super::*;

    const STEPS_PER_SECOND: u64 = 480;

    fn snapshot(tick: u64) -> Snapshot {
        Snapshot {
            tick,
            sim_time: tick as f64 / STEPS_PER_SECOND as f64,
            ..Snapshot::default()
        }
    }

    fn event(tick: u64, kind: EventKind) -> TimedEvent {
        TimedEvent {
            video_time: 0.0,
            event: SimEvent {
                tick,
                kind,
                position: [540.0, 1200.0],
                intensity: 1.0,
                count: 1,
            },
        }
    }

    /// Events of `ticks` in a crowded arena: several hundred per video frame.
    fn crowded(ticks: std::ops::RangeInclusive<u64>) -> Vec<TimedEvent> {
        ticks
            .flat_map(|tick| {
                let kinds = [EventKind::WallHit, EventKind::BladeHit, EventKind::Spawn];
                let balls = std::iter::repeat_n(EventKind::BallHit, 40);
                kinds
                    .into_iter()
                    .chain(balls)
                    .map(move |kind| event(tick, kind))
            })
            .collect()
    }

    #[test]
    fn the_number_of_particles_is_limited() {
        let mut effects = Effects::new(1);
        for frame in 1..=120 {
            effects.advance(&snapshot(frame * 8), &crowded(frame * 8 - 7..=frame * 8));
            assert!(effects.particle_count() <= MAX_HIT_PARTICLES);
        }
        assert!(effects.particle_count() > 100);

        // The burst still gets its share, and repeating it does not break the limit.
        let before = effects.particle_count();
        effects.advance(&snapshot(960), &[event(960, EventKind::Burst)]);
        assert_eq!(effects.particle_count(), before + BURST_PARTICLES);
        for _ in 0..20 {
            effects.advance(&snapshot(960), &[event(960, EventKind::Burst)]);
        }
        // No press, so its share stays free for the burst.
        assert_eq!(effects.particle_count(), MAX_PARTICLES);

        effects.advance(&snapshot(960 + 2 * STEPS_PER_SECOND), &[]);
        assert_eq!(effects.particle_count(), 0);
    }

    #[test]
    fn skipped_frames_leave_the_same_state() {
        let mut every_frame = Effects::new(5);
        let mut skipping = Effects::new(5);
        let mut waiting = Vec::new();
        for frame in 1..=90_u64 {
            // The last frames are slow motion.
            let ticks = if frame <= 60 {
                frame * 8 - 7..=frame * 8
            } else {
                480 + (frame - 60) * 2 - 1..=480 + (frame - 60) * 2
            };
            let now = snapshot(*ticks.end());
            let events = crowded(ticks);
            every_frame.advance(&now, &events);
            waiting.extend(events);
            if frame % 7 == 0 || frame == 90 {
                skipping.advance(&now, &waiting);
                waiting.clear();
                assert_eq!(every_frame, skipping, "frame {frame}");
            }
        }
        assert!(every_frame.particle_count() > 0);
    }

    #[test]
    fn a_reset_run_repeats_itself() {
        let run = |effects: &mut Effects| {
            effects.advance(&snapshot(8), &crowded(1..=8));
            effects.clone()
        };
        let mut effects = Effects::new(3);
        let first = run(&mut effects);
        effects.reset(3);
        assert_eq!(effects.particle_count(), 0);
        assert_eq!(run(&mut effects), first);
        assert_ne!(run(&mut Effects::new(4)), first);
    }

    #[test]
    fn particles_follow_simulated_time() {
        let mut effects = Effects::new(1);
        effects.advance(&snapshot(100), &[event(100, EventKind::WallHit)]);
        let at = |tick| effects.sparks(snapshot(tick).sim_time).collect::<Vec<_>>();
        let start = at(100);
        assert!(start.len() >= 8);
        // They leave the bottom of the ring upwards.
        assert!(start.iter().all(|spark| spark.velocity[1] < 0.0));
        for (now, later) in start.iter().zip(at(110)) {
            assert!(later.position[1] < now.position[1]);
            assert!(later.strength < now.strength);
        }
        // Nothing moves while simulated time stands still.
        assert_eq!(at(110), at(110));
        assert!(at(99).is_empty());
    }

    #[test]
    fn particles_age_as_fast_as_simulated_time() {
        let mut effects = Effects::new(1);
        effects.advance(&snapshot(100), &[event(100, EventKind::WallHit)]);
        let at = |seconds: f64| {
            let sparks = effects.sparks(snapshot(100).sim_time + seconds);
            sparks.map(|spark| spark.strength).collect::<Vec<_>>()
        };
        // Sparks of the wall live between a quarter and half a second.
        let born = at(0.0);
        assert!(born.iter().all(|&strength| strength == 1.0));
        assert_eq!(at(0.24).len(), born.len());
        for strength in at(0.1) {
            assert!((0.599..=0.801).contains(&strength), "{strength}");
        }
        let left = at(0.375).len();
        assert!(left > 0 && left < born.len(), "{left} of {}", born.len());
        assert!(at(0.5).is_empty());
    }

    #[test]
    fn a_press_strikes_sparks_out_of_its_gap() {
        let press = |tick| {
            let mut now = snapshot(tick);
            let ends = [[340.0, 1097.0], [740.0, 1097.0]];
            now.parts = vec![sekans_sim::Part::bar(ends, 6.0, Material::Face)];
            now
        };
        // As many wall hits as possible must not take the place of the sparks.
        let mut events = crowded(1..=8);
        let mut squeeze = event(8, EventKind::Squeeze);
        squeeze.event.position = [700.0, 1097.0];
        events.extend([squeeze; 40]);
        let mut effects = Effects::new(1);
        effects.advance(&press(8), &events);
        let sparks: Vec<_> = effects
            .sparks(press(8).sim_time)
            .filter(|spark| spark.tint == Tint::Press)
            .collect();
        assert!((20..=MAX_PRESS_PARTICLES).contains(&sparks.len()));
        for spark in sparks {
            let [x, y] = spark.velocity;
            assert!(x > 1.3 * y.abs(), "to the nearer side");
        }

        // Arms without faces do not strike any.
        let mut effects = Effects::new(1);
        effects.advance(&snapshot(8), &[squeeze; 40]);
        assert_eq!(effects.particle_count(), 0);
    }

    #[test]
    fn random_numbers_fill_their_range() {
        let mut random = Random(0);
        let values: Vec<f32> = (0..10_000).map(|_| random.unit()).collect();
        assert!(values.iter().all(|value| (0.0..1.0).contains(value)));
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        assert!((mean - 0.5).abs() < 0.02, "mean {mean}");
    }
}
