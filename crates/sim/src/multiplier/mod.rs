//! "Top Katlama": balls multiply when they hit the outer circle or get squeezed by the arms.

mod arms;
mod births;
mod burst;
mod random;

use sekans_config::{BallMultiplierConfig, SpawnRule, limits};

use crate::physics::{Arm, Obstacle, World, WorldSettings};
use crate::{
    Arena, Ball, EventKind, FINALE_BURST_AT, FINALE_DURATION, FRAMES_PER_SECOND, Finale, GameMode,
    Outcome, RunStatus, SimEvent, Snapshot, Speed, StepRate,
};
use arms::Arms;
use births::{Birth, Births};
use burst::Burst;
use random::Random;

/// Counts that are celebrated on the way. The goal has its own event.
const MILESTONES: [u32; 8] = [10, 50, 100, 250, 500, 1000, 2500, 5000];

/// Balls that a squeezed ball adds.
const SQUEEZE_BIRTHS: u32 = 2;

const BURST_FRAME: u32 = (FINALE_BURST_AT * FRAMES_PER_SECOND as f32) as u32;
const LAST_FRAME: u32 = (FINALE_DURATION * FRAMES_PER_SECOND as f32) as u32;

/// The running game.
pub(crate) struct BallMultiplier {
    rule: SpawnRule,
    goal: u32,
    min_impact_speed: f32,
    /// In steps, like all times below.
    ball_cooldown: u64,
    double_cooldown: u64,
    time_limit: u64,

    random: Random,
    motion: Arms,
    /// Where the arms are now.
    arms: Vec<Arm>,
    world: World,
    /// Says more about the balls of the world, in the same order.
    balls: Vec<BallState>,
    births: Births,
    /// Step from which on the total may double again.
    double_from: u64,
    hits: HitBudgets,
    /// Working memory for the indices of balls.
    squeezed: Vec<u32>,

    tick: u64,
    phase: Phase,
    /// Replaces the world once the balls have burst out.
    burst: Option<Burst>,
}

struct BallState {
    generation: u32,
    /// Step from which on the ball may multiply again.
    ready_from: u64,
    /// Last closing of the arms that squeezed the ball, or its parent before it was born.
    squeezed_in: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    Playing,
    Finale {
        /// Step that started it.
        tick: u64,
        outcome: Outcome,
        /// Video frames that began since.
        frames: u32,
    },
}

/// Keeps crowded moments from flooding the list of events. Each kind of hit has its own budget.
struct HitBudgets {
    /// Budget that comes back per step.
    refill: f32,
    wall: f32,
    arm: f32,
    ball: f32,
}

impl HitBudgets {
    const PER_SECOND: f32 = 240.0;
    const MOST: f32 = 8.0;

    fn new(rate: StepRate) -> Self {
        Self {
            refill: Self::PER_SECOND * rate.dt(),
            wall: Self::MOST,
            arm: Self::MOST,
            ball: Self::MOST,
        }
    }

    fn refill(&mut self) {
        for budget in [&mut self.wall, &mut self.arm, &mut self.ball] {
            *budget = (*budget + self.refill).min(Self::MOST);
        }
    }

    /// Whether one more event fits. A hit that `counts` is always reported.
    fn take(budget: &mut f32, counts: bool) -> bool {
        let fits = *budget >= 1.0;
        if fits {
            *budget -= 1.0;
        }
        fits || counts
    }
}

impl BallMultiplier {
    /// Needs a valid config.
    pub fn new(config: &BallMultiplierConfig, seed: u64) -> Self {
        let motion = Arms::new(config);
        let mut arms = Vec::new();
        motion.place(0.0, &mut arms);
        let settings = WorldSettings {
            gravity: config.gravity,
            bounce: config.bounce,
            max_speed: config.max_speed,
            max_balls: config.max_balls,
            ball_radius: config.ball_radius,
            hub_radius: motion.hub_radius(),
        };
        let world = World::new(settings, &arms);
        let rate = world.step_rate();
        let steps = |seconds: f32| (f64::from(seconds) * f64::from(rate.hz())).ceil() as u64;
        // The video consists of whole frames.
        let frames = (f64::from(config.time_limit) * f64::from(FRAMES_PER_SECOND)).round() as u64;
        let max_balls = config.max_balls as usize;
        let mut game = Self {
            rule: config.spawn_rule,
            goal: config.goal,
            min_impact_speed: config.min_impact_speed,
            ball_cooldown: steps(config.ball_cooldown),
            double_cooldown: steps(limits::MIN_DOUBLE_COOLDOWN),
            time_limit: frames * u64::from(rate.steps_per_frame(Speed::Normal)),
            random: Random::new(seed),
            motion,
            arms,
            world,
            balls: Vec::with_capacity(max_balls),
            births: Births::new(rate, max_balls),
            double_from: 0,
            hits: HitBudgets::new(rate),
            squeezed: Vec::with_capacity(2 * max_balls),
            tick: 0,
            phase: Phase::Playing,
            burst: None,
        };
        for _ in 0..config.initial_balls {
            let place = births::starting_place(&game.world, &game.arms, &mut game.random);
            let speed = config.max_speed * game.random.between(0.1, 0.25);
            let velocity = game.random.direction().map(|value| value * speed);
            game.world.add_ball(place, velocity);
            game.balls.push(BallState {
                generation: 0,
                ready_from: 0,
                squeezed_in: None,
            });
        }
        game
    }

    /// Number the counter shows.
    fn count(&self) -> u32 {
        self.balls.len() as u32
    }

    fn time(&self) -> f64 {
        self.tick as f64 / f64::from(self.world.step_rate().hz())
    }

    fn event(&self, kind: EventKind, position: [f32; 2], intensity: f32) -> SimEvent {
        SimEvent {
            tick: self.tick,
            kind,
            position,
            intensity,
            count: self.count(),
        }
    }

    fn play_step(&mut self, events: &mut Vec<SimEvent>) {
        self.motion.place(self.time(), &mut self.arms);
        self.world.step(&self.arms);
        let playing = matches!(self.phase, Phase::Playing);
        self.report_impacts(playing, events);
        if playing {
            self.multiply_squeezed();
            self.bear(events);
            self.check_end(events);
        }
    }

    /// Turns impacts into events and lets hits on the wall multiply.
    fn report_impacts(&mut self, playing: bool, events: &mut Vec<SimEvent>) {
        self.hits.refill();
        for index in 0..self.world.impacts().len() {
            let impact = self.world.impacts()[index];
            let intensity = (impact.speed / self.world.settings().max_speed).min(1.0);
            let counts = playing
                && impact.obstacle == Obstacle::Wall
                && impact.speed > self.min_impact_speed
                && self.multiply_at_wall(impact.ball, intensity);
            let (kind, budget) = match impact.obstacle {
                Obstacle::Wall => (EventKind::WallHit, &mut self.hits.wall),
                Obstacle::Hub | Obstacle::Arm(_) => (EventKind::BladeHit, &mut self.hits.arm),
                Obstacle::Ball(_) => (EventKind::BallHit, &mut self.hits.ball),
            };
            if HitBudgets::take(budget, counts) {
                events.push(self.event(kind, impact.position, intensity));
            }
        }
    }

    /// Plans the balls that follow from a fast hit on the wall. Returns whether there are any.
    fn multiply_at_wall(&mut self, ball: u32, intensity: f32) -> bool {
        if self.tick < self.balls[ball as usize].ready_from {
            return false;
        }
        let births = match self.rule {
            SpawnRule::PlusOne => 1,
            SpawnRule::PlusTwo => 2,
            SpawnRule::PlusThree => 3,
            SpawnRule::DoubleTotal => {
                // Every ball gets one child, but not before those of the last time are there.
                if self.tick < self.double_from || !self.births.is_empty() {
                    return false;
                }
                self.double_from = self.tick + self.double_cooldown;
                for parent in 0..self.count() {
                    self.plan(parent, intensity, None);
                }
                self.balls[ball as usize].ready_from = self.tick + self.ball_cooldown;
                return true;
            }
        };
        for _ in 0..births {
            self.plan(ball, intensity, None);
        }
        self.balls[ball as usize].ready_from = self.tick + self.ball_cooldown;
        true
    }

    /// Plans two more balls for each ball that is stuck between the closing arms.
    ///
    /// The arms never close completely, so a stuck ball may touch only one of them at a time. It
    /// counts as squeezed when it touches one and has no room for a second ball beside it. A ball
    /// and its children count once per closing.
    fn multiply_squeezed(&mut self) {
        let Some(closing) = self.motion.closing(self.time()) else {
            return;
        };
        let mut squeezed = std::mem::take(&mut self.squeezed);
        squeezed.clear();
        squeezed.extend(self.world.arm_contacts().map(|(ball, _)| ball));
        for &ball in &squeezed {
            let state = &mut self.balls[ball as usize];
            if self.tick < state.ready_from
                || state.squeezed_in == Some(closing)
                || !self
                    .motion
                    .is_narrow(&self.arms, self.world.center(ball as usize))
            {
                continue;
            }
            state.squeezed_in = Some(closing);
            state.ready_from = self.tick + self.ball_cooldown;
            for _ in 0..SQUEEZE_BIRTHS {
                self.plan(ball, 0.5, Some(closing));
            }
        }
        self.squeezed = squeezed;
    }

    /// Adds a ball to the queue. There are never more than the goal needs.
    fn plan(&mut self, parent: u32, intensity: f32, squeezed_in: Option<u32>) {
        if self.balls.len() + self.births.len() < self.goal as usize {
            self.births.plan(Birth {
                parent,
                intensity,
                squeezed_in,
                wait_until: None,
            });
        }
    }

    /// Lets planned balls appear.
    fn bear(&mut self, events: &mut Vec<SimEvent>) {
        self.births.start_step();
        while let Some((birth, place)) =
            self.births
                .next(self.tick, &self.world, &self.arms, &mut self.random)
        {
            let parent = birth.parent as usize;
            // Different enough to go separate ways soon.
            let [x, y] = self.world.velocity(parent);
            let [dx, dy] = self.random.in_disc(0.08 * self.world.settings().max_speed);
            if !self.world.add_ball(place, [x + dx, y + dy]) {
                break;
            }
            self.balls.push(BallState {
                generation: self.balls[parent].generation + 1,
                ready_from: self.tick + self.ball_cooldown,
                squeezed_in: birth.squeezed_in,
            });
            events.push(self.event(EventKind::Spawn, place, birth.intensity));
            let count = self.count();
            if count < self.goal && MILESTONES.contains(&count) {
                events.push(self.event(EventKind::Milestone(count), place, 1.0));
            }
        }
    }

    fn check_end(&mut self, events: &mut Vec<SimEvent>) {
        let outcome = if self.count() >= self.goal {
            Outcome::GoalReached
        } else if self.tick >= self.time_limit {
            Outcome::TimeUp
        } else {
            return;
        };
        let center = Arena::STANDARD.center;
        if outcome == Outcome::GoalReached {
            events.push(self.event(EventKind::Goal, center, 1.0));
        }
        events.push(self.event(EventKind::Finale, center, 1.0));
        self.births.clear();
        self.phase = Phase::Finale {
            tick: self.tick,
            outcome,
            frames: 0,
        };
    }
}

impl GameMode for BallMultiplier {
    fn step_rate(&self) -> StepRate {
        self.world.step_rate()
    }

    fn begin_frame(&mut self) -> Speed {
        let Phase::Finale { frames, .. } = &mut self.phase else {
            return Speed::Normal;
        };
        *frames += 1;
        if *frames <= BURST_FRAME {
            Speed::SlowMotion
        } else {
            Speed::Normal
        }
    }

    fn step(&mut self, events: &mut Vec<SimEvent>) {
        self.tick += 1;
        let is_over = matches!(self.phase, Phase::Finale { frames, .. } if frames > BURST_FRAME);
        if !is_over {
            self.play_step(events);
            return;
        }
        if self.burst.is_none() {
            let places = (0..self.world.len())
                .map(|ball| self.world.center(ball))
                .collect();
            let gravity = self.world.settings().gravity;
            self.burst = Some(Burst::new(places, gravity, &mut self.random));
            events.push(self.event(EventKind::Burst, Arena::STANDARD.center, 1.0));
        }
        let dt = self.world.step_rate().dt();
        if let Some(burst) = &mut self.burst {
            burst.step(dt);
        }
        // The arms fade out while they go on moving.
        self.motion.place(self.time(), &mut self.arms);
    }

    fn snapshot(&self, out: &mut Snapshot) {
        // Without `..`, so that a new field cannot be forgotten.
        let Snapshot {
            tick,
            sim_time,
            arena,
            ball_radius,
            balls,
            arms,
            hub_radius,
            blades,
            count,
            goal,
            finale,
        } = out;
        *tick = self.tick;
        *sim_time = self.time();
        *arena = Arena::STANDARD;
        *ball_radius = self.world.settings().ball_radius;
        balls.clear();
        balls.extend(self.balls.iter().enumerate().map(|(ball, state)| Ball {
            center: match &self.burst {
                Some(burst) => burst.places()[ball],
                None => self.world.center(ball),
            },
            generation: state.generation,
        }));
        arms.clone_from(&self.arms);
        *hub_radius = self.motion.hub_radius();
        *blades = self.motion.blades(self.time());
        *count = self.count();
        *goal = self.goal;
        *finale = match self.phase {
            Phase::Playing => None,
            Phase::Finale {
                outcome, frames, ..
            } => Some(Finale {
                outcome,
                count: self.count(),
                elapsed: frames as f32 / FRAMES_PER_SECOND as f32,
            }),
        };
    }

    fn status(&self) -> RunStatus {
        match self.phase {
            Phase::Playing => RunStatus::Running,
            Phase::Finale { frames, .. } if frames >= LAST_FRAME => RunStatus::Finished,
            Phase::Finale { tick, .. } => RunStatus::Finale { tick },
        }
    }
}

#[cfg(test)]
mod tests {
    use sekans_config::BladeMotion;

    use super::*;

    #[test]
    fn a_step_needs_no_new_memory() {
        for motion in BladeMotion::ALL {
            let config = BallMultiplierConfig {
                blade_motion: motion,
                spawn_rule: SpawnRule::PlusThree,
                ..BallMultiplierConfig::default()
            };
            let mut game = BallMultiplier::new(&config, 2);
            let capacities = |game: &BallMultiplier| {
                [
                    game.arms.capacity(),
                    game.balls.capacity(),
                    game.squeezed.capacity(),
                    game.births.capacity(),
                ]
            };
            let before = capacities(&game);
            let mut events = Vec::new();
            while game.count() < 900 && matches!(game.phase, Phase::Playing) {
                game.step(&mut events);
            }
            assert!(game.count() >= 900, "{motion:?}: {}", game.count());
            assert_eq!(capacities(&game), before);
        }
    }

    #[test]
    fn crowded_moments_do_not_flood_the_events() {
        let mut hits = HitBudgets::new(StepRate::Hz480);
        let mut reported = 0;
        for _ in 0..480 {
            hits.refill();
            for _ in 0..50 {
                reported += u32::from(HitBudgets::take(&mut hits.ball, false));
            }
        }
        assert!((240..=248).contains(&reported), "{reported}");
        // Hits with a result are never left out.
        assert!(HitBudgets::take(&mut hits.ball, true));
    }

    fn squeezing(motion: BladeMotion, seed: u64) -> BallMultiplier {
        let config = BallMultiplierConfig {
            blade_motion: motion,
            blade_length: 378.0,
            ..BallMultiplierConfig::default()
        };
        BallMultiplier::new(&config, seed)
    }

    #[test]
    fn squeezed_balls_multiply_once_per_closing() {
        for motion in [BladeMotion::Scissors, BladeMotion::Press] {
            let mut multiplied = 0;
            for seed in 1..=20 {
                let mut game = squeezing(motion, seed);
                // Only squeezing multiplies.
                game.min_impact_speed = f32::MAX;
                let mut events = Vec::new();
                // The arms close and open once in two seconds.
                for _ in 0..10 {
                    let before = game.count();
                    for _ in 0..480 {
                        game.step(&mut events);
                    }
                    assert!(
                        game.count() <= 3 * before,
                        "{motion:?} {seed}: {before} to {}",
                        game.count()
                    );
                }
                assert_eq!(game.count() % 2, 1, "always two at once");
                multiplied += u32::from(game.count() > 1);
            }
            // A single ball is often somewhere else when the arms close.
            assert!(multiplied >= 2, "{motion:?}: {multiplied}");
        }
        let mut game = squeezing(BladeMotion::Spin, 1);
        game.min_impact_speed = f32::MAX;
        let mut events = Vec::new();
        (0..4800).for_each(|_| game.step(&mut events));
        assert_eq!(game.count(), 1, "turning arms squeeze nothing");
    }

    #[test]
    fn squeezing_matters_in_a_game_that_starts_with_one_ball() {
        for motion in [BladeMotion::Scissors, BladeMotion::Press] {
            for seed in 1..=3 {
                let mut game = squeezing(motion, seed);
                let mut events = Vec::new();
                while matches!(game.phase, Phase::Playing) {
                    game.step(&mut events);
                }
                let squeezed = |ball: &&BallState| ball.squeezed_in.is_some();
                let share = game.balls.iter().filter(squeezed).count() as f32 / game.count() as f32;
                assert!((0.1..0.5).contains(&share), "{motion:?} {seed}: {share}");
            }
        }
    }
}
