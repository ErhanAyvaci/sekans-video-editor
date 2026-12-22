//! "Top Katlama": balls multiply when they hit the outer circle or get squeezed by the arms.

mod arms;
mod births;
mod burst;
mod effect;
mod mouth;
mod random;
mod returns;

use sekans_config::{BallMultiplierConfig, SpawnRule, SqueezeEffect, limits};

use crate::physics::{Arm, Obstacle, World, WorldSettings};
use crate::{
    Arena, Ball, EventKind, FINALE_BURST_AT, FINALE_DURATION, FRAMES_PER_SECOND, Finale, GameMode,
    Outcome, RunStatus, SimEvent, Snapshot, Speed, StepRate,
};
use arms::Arms;
use births::{Birth, Births};
use burst::Burst;
use effect::{Effect, Held};
use mouth::{Mouth, Spot};
use random::Random;
use returns::{Return, Returns};

/// Counts that are celebrated on the way. The goal has its own event.
const MILESTONES: [u32; 8] = [10, 50, 100, 250, 500, 1000, 2500, 5000];

/// Balls that a squeezed ball adds.
const SQUEEZE_BIRTHS: usize = 2;
/// Balls that multiply when the arms meet, as a share of the goal. The others that are caught come
/// back alone, so that a crowd cannot end the game at once.
const MULTIPLYING_SHARE: f32 = 0.02;
/// The same for small goals.
const LEAST_MULTIPLYING: u32 = 2;
/// Strength of the events that a squeezed ball causes.
const SQUEEZE_INTENSITY: f32 = 0.5;
/// Free space between the arms, in ball diameters, at which a ball is caught.
const CATCHING_WIDTH: f32 = 1.05;
/// Overlap of two balls, as a share of their diameter, that shows that they cannot get out of the
/// way of closing arms. Fast balls overlap for a moment when they hit each other, so it has to
/// last for some steps.
const CROWDED: f32 = 0.25;
const CROWDED_SECONDS: f32 = 0.015;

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
    returns: Returns,
    squeeze_effect: SqueezeEffect,
    /// Most balls that multiply per meeting of the arms.
    most_multiplying: u32,
    /// Last meeting that caught a ball, and how many balls multiply there.
    multiplying: (u32, u32),
    /// Step from which on the total may double again.
    double_from: u64,
    hits: HitBudgets,
    /// Steps for which two balls have to overlap before one of them is caught.
    crowded_steps: u8,
    /// Working memory for the balls to catch.
    caught: Vec<(u32, Spot, bool)>,

    tick: u64,
    phase: Phase,
    /// Replaces the world once the balls have burst out.
    burst: Option<Burst>,
}

struct BallState {
    generation: u32,
    /// Step from which on the ball may multiply again.
    ready_from: u64,
    effect: Effect,
    /// How many steps in a row it overlapped another ball between closing arms, and the last one.
    crowded: (u8, u64),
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

impl BallState {
    fn new(generation: u32, ready_from: u64, effect: Effect) -> Self {
        Self {
            generation,
            ready_from,
            effect,
            crowded: (0, 0),
        }
    }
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
            returns: Returns::new(rate, max_balls),
            squeeze_effect: config.squeeze_effect,
            most_multiplying: LEAST_MULTIPLYING
                .max((config.goal as f32 * MULTIPLYING_SHARE).round() as u32),
            multiplying: (0, 0),
            double_from: 0,
            hits: HitBudgets::new(rate),
            crowded_steps: steps(CROWDED_SECONDS) as u8,
            caught: Vec::with_capacity(max_balls),
            tick: 0,
            phase: Phase::Playing,
            burst: None,
        };
        for _ in 0..config.initial_balls {
            let place = births::starting_place(&game.world, &game.arms, &mut game.random);
            let speed = config.max_speed * game.random.between(0.1, 0.25);
            let velocity = game.random.direction().map(|value| value * speed);
            game.world.add_ball(place, velocity);
            game.balls.push(BallState::new(0, 0, Effect::None));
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

    /// What is visible of a ball.
    fn picture(&self, index: usize) -> Ball {
        let state = &self.balls[index];
        let center = match &self.burst {
            Some(burst) => burst.places()[index],
            None => self.world.center(index),
        };
        let mut ball = Ball::new(center, state.generation);
        if state.effect != Effect::None {
            let radius = self.world.settings().ball_radius;
            let [closing, _] = self.motion.mouths(self.time());
            state.effect.apply(
                &mut ball,
                radius,
                closing.as_ref(),
                self.tick,
                self.world.step_rate(),
            );
        }
        ball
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
        let playing = matches!(self.phase, Phase::Playing);
        let time = self.time();
        let [closing, opening] = self.motion.mouths(time);
        self.motion.place(time, &mut self.arms);
        if let Some(mouth) = &closing {
            // Before the arms move, so that no ball has to give way where it cannot.
            self.find_stuck(mouth);
            self.catch(mouth, playing, events);
        }
        self.world.step(&self.arms);
        if let Some(mouth) = &closing {
            self.find_crowded(mouth);
            self.catch(mouth, playing, events);
        }
        self.report_impacts(playing, events);
        self.let_out(opening.as_ref(), events);
        if playing {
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
                    self.plan(parent, intensity);
                }
                self.balls[ball as usize].ready_from = self.tick + self.ball_cooldown;
                return true;
            }
        };
        for _ in 0..births {
            self.plan(ball, intensity);
        }
        self.balls[ball as usize].ready_from = self.tick + self.ball_cooldown;
        true
    }

    /// Lists the balls for which there will be no more room between the arms.
    fn find_stuck(&mut self, mouth: &Mouth) {
        let least = CATCHING_WIDTH * 2.0 * self.world.settings().ball_radius;
        self.caught.clear();
        for ball in 0..self.world.len() {
            if !self.world.is_held(ball)
                && let Some(spot) = mouth.locate(self.world.center(ball))
                && spot.width < least
                // The round ends push it out of the way.
                && !spot.beyond
            {
                self.caught.push((ball as u32, spot, false));
            }
        }
    }

    /// Lists balls that are pressed into others, because they do not get out from between the arms
    /// fast enough.
    fn find_crowded(&mut self, mouth: &Mouth) {
        self.caught.clear();
        for (first, second, overlap) in self.world.overlaps() {
            if overlap < CROWDED {
                continue;
            }
            // One of them is enough. The arms are closer to the one in the narrower place.
            let spots = [first, second].map(|ball| {
                let spot = mouth.locate(self.world.center(ball as usize));
                spot.map(|spot| (ball, spot))
            });
            let narrower = spots
                .into_iter()
                .flatten()
                .min_by(|(_, a), (_, b)| a.width.total_cmp(&b.width));
            let Some((ball, spot)) = narrower else {
                continue;
            };
            let (steps, last) = &mut self.balls[ball as usize].crowded;
            if *last == self.tick {
                continue;
            }
            *steps = if *last + 1 == self.tick {
                *steps + 1
            } else {
                1
            };
            *last = self.tick;
            if *steps >= self.crowded_steps {
                *steps = 0;
                self.caught.push((ball, spot, true));
            }
        }
    }

    /// Takes the listed balls out of the physics until the arms open again.
    ///
    /// Each of them is followed by two new ones, up to a limit per meeting of the arms. A ball
    /// that is held cannot be caught again, so it counts once per meeting.
    fn catch(&mut self, mouth: &Mouth, playing: bool, events: &mut Vec<SimEvent>) {
        if self.multiplying.0 != mouth.number {
            self.multiplying = (mouth.number, 0);
        }
        let swelling = (Effect::SWELLING * self.world.step_rate().hz() as f32) as u64;
        for index in 0..self.caught.len() {
            let (ball, spot, is_early) = self.caught[index];
            let multiplies = playing
                && self.multiplying.1 < self.most_multiplying
                && self.planned() + SQUEEZE_BIRTHS <= self.goal as usize;
            let swells = multiplies && self.squeeze_effect == SqueezeEffect::Swell;
            let center = self.world.center(ball as usize);
            self.world.hold(ball as usize);
            self.balls[ball as usize].effect = Effect::Held(Held {
                since: self.tick,
                center,
                middle: mouth.point(spot.along, 0.0),
                meeting: mouth.number,
                along: spot.along,
                is_early,
                swells,
            });
            let entry = Return {
                ball,
                is_child: false,
                meeting: mouth.number,
                along: spot.along,
                from: self.tick + if swells { swelling } else { 0 },
            };
            self.returns.plan(entry);
            if multiplies {
                self.multiplying.1 += 1;
                for _ in 0..SQUEEZE_BIRTHS {
                    self.returns.plan(Return {
                        is_child: true,
                        ..entry
                    });
                }
                events.push(self.event(EventKind::Squeeze, center, SQUEEZE_INTENSITY));
            }
        }
        self.caught.clear();
    }

    /// Lets caught balls and their children come out between the opening arms.
    fn let_out(&mut self, opening: Option<&Mouth>, events: &mut Vec<SimEvent>) {
        let first = self.balls.len();
        let ready_from = self.tick + self.ball_cooldown;
        let speed = 0.25 * self.world.settings().max_speed;
        self.returns.step(
            self.tick,
            opening,
            &mut self.world,
            &self.arms,
            &mut self.random,
            |world, random, entry, place| {
                let parent = &mut self.balls[entry.ball as usize];
                let velocity = random.in_disc(speed);
                let effect = if self.squeeze_effect == SqueezeEffect::Swell
                    && (entry.is_child
                        || matches!(parent.effect, Effect::Held(held) if held.swells))
                {
                    Effect::pop(self.tick)
                } else {
                    Effect::emerge(self.tick)
                };
                if entry.is_child {
                    let generation = parent.generation + 1;
                    if world.add_ball(place, velocity) {
                        self.balls
                            .push(BallState::new(generation, ready_from, effect));
                    }
                } else {
                    world.release(entry.ball as usize, place, velocity);
                    parent.effect = effect;
                    parent.ready_from = ready_from;
                }
            },
        );
        for ball in first..self.balls.len() {
            self.report_birth(ball, SQUEEZE_INTENSITY, events);
        }
    }

    /// Balls that are there or on their way.
    fn planned(&self) -> usize {
        self.balls.len() + self.births.len() + self.returns.children()
    }

    /// Adds a ball to the queue. There are never more than the goal needs.
    fn plan(&mut self, parent: u32, intensity: f32) {
        if self.planned() < self.goal as usize {
            self.births.plan(Birth {
                parent,
                intensity,
                wait_until: None,
            });
        }
    }

    /// Tells about a new ball, which is `index` in the order of birth.
    fn report_birth(&self, index: usize, intensity: f32, events: &mut Vec<SimEvent>) {
        let position = self.world.center(index);
        let count = index as u32 + 1;
        let mut event = self.event(EventKind::Spawn, position, intensity);
        event.count = count;
        events.push(event);
        if count < self.goal && MILESTONES.contains(&count) {
            event.kind = EventKind::Milestone(count);
            event.intensity = 1.0;
            events.push(event);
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
            self.balls.push(BallState::new(
                self.balls[parent].generation + 1,
                self.tick + self.ball_cooldown,
                Effect::None,
            ));
            self.report_birth(self.balls.len() - 1, birth.intensity, events);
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
        self.returns.drop_children();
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
            let places = (0..self.balls.len())
                .map(|ball| self.picture(ball).center)
                .collect();
            for state in &mut self.balls {
                // The arms let go of everything.
                if matches!(state.effect, Effect::Held(_)) {
                    state.effect = Effect::emerge(self.tick);
                }
            }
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
        balls.extend((0..self.balls.len()).map(|ball| self.picture(ball)));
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
