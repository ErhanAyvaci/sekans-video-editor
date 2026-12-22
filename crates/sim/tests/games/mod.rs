//! Plays whole games and checks in every frame what must always be true.
//! Not every test file uses all of it.
#![allow(dead_code)]

use sekans_config::{ArmConfig, BallMultiplierConfig, GameConfig, ProjectConfig, styles};
use sekans_sim::{Arena, EventKind, Material, Outcome, Shape, Simulation, Snapshot, TimedEvent};

/// What is left of a game.
#[derive(Debug, PartialEq)]
pub struct Record {
    pub events: Vec<TimedEvent>,
    /// Depends on every number of every snapshot.
    pub digest: u64,
    /// The same without what follows on the first second of the finale.
    pub digest_before_burst: u64,
    pub frames: u64,
    pub finale_frame: u64,
    pub outcome: Outcome,
    pub bursts: bool,
    pub count: u32,
    pub most_balls: usize,
}

impl Record {
    /// Seconds of all events of a kind.
    pub fn times(&self, kind: EventKind) -> Vec<f64> {
        let events = self.events.iter().filter(|timed| timed.event.kind == kind);
        events.map(|timed| timed.video_time).collect()
    }

    pub fn only(&self, kind: EventKind) -> TimedEvent {
        let mut events = self.events.iter().filter(|timed| timed.event.kind == kind);
        let event = *events.next().expect("it has to happen");
        assert!(events.next().is_none(), "{kind:?} happened twice");
        event
    }

    /// Counter at a second of the video.
    pub fn count_at(&self, time: f64) -> u32 {
        let mut events = self.events.iter().rev();
        let last = events.find(|timed| timed.video_time <= time);
        last.map_or(1, |timed| timed.event.count)
    }
}

pub fn game(config: &mut ProjectConfig) -> &mut BallMultiplierConfig {
    let GameConfig::BallMultiplier(game) = &mut config.mode;
    game
}

/// Every way in which the arms can move, with their usual sizes. A new style is part of all tests.
pub fn motions() -> impl Iterator<Item = ArmConfig> {
    motions_for(BallMultiplierConfig::default().ball_radius)
}

/// The same for balls of another size.
pub fn motions_for(ball_radius: f32) -> impl Iterator<Item = ArmConfig> {
    let styles = styles::ALL.iter();
    styles.flat_map(move |style| ArmConfig::variants(style, ball_radius))
}

/// Defaults with some changes.
pub fn change(seed: u64, change: impl FnOnce(&mut BallMultiplierConfig)) -> ProjectConfig {
    let mut config = ProjectConfig {
        seed,
        ..ProjectConfig::default()
    };
    change(game(&mut config));
    config
}

pub fn play(config: &ProjectConfig) -> Record {
    let mut simulation = Simulation::from_config(config).expect("a valid config");
    let GameConfig::BallMultiplier(game) = &config.mode;
    let mut events = Vec::new();
    let mut snapshot = Snapshot::default();
    let mut before = Snapshot::default();
    let mut digest = 0xcbf2_9ce4_8422_2325u64;
    let mut digest_before_burst = digest;
    let mut finale_frame = None;
    let mut most_balls = 0;
    loop {
        simulation.snapshot(&mut snapshot);
        check(&snapshot, &before, game);
        digest = fold(digest, &snapshot);
        if snapshot.finale.is_none_or(|finale| finale.elapsed <= 1.0) {
            digest_before_burst = digest;
        }
        most_balls = most_balls.max(snapshot.balls.len());
        if snapshot.finale.is_some() {
            finale_frame.get_or_insert(simulation.frame());
        }
        if simulation.is_finished() {
            break;
        }
        std::mem::swap(&mut snapshot, &mut before);
        simulation.advance_frame(&mut events);
    }
    for timed in &events {
        let event = &timed.event;
        assert!(event.position.into_iter().all(f32::is_finite), "{event:?}");
        assert!((0.0..=1.0).contains(&event.intensity), "{event:?}");
        assert!(event.count <= game.max_balls, "{event:?}");
    }
    assert!(events.is_sorted_by(|a, b| a.video_time <= b.video_time));
    let finale = snapshot.finale.expect("every game ends with a finale");
    Record {
        events,
        digest,
        digest_before_burst,
        frames: simulation.frame(),
        finale_frame: finale_frame.unwrap(),
        outcome: finale.outcome,
        bursts: finale.bursts,
        count: finale.count,
        most_balls,
    }
}

fn check(now: &Snapshot, before: &Snapshot, game: &BallMultiplierConfig) {
    let tick = now.tick;
    let radius = now.ball_radius;
    let Arena {
        center: [x, y],
        radius: limit,
    } = now.arena;
    assert_eq!(radius, game.ball_radius);
    assert_eq!((now.count, now.goal), (now.balls.len() as u32, game.goal));
    assert!(now.count >= before.count && now.count <= game.max_balls);

    let motion = game.arms.motion(radius);
    let mut arms = Vec::new();
    motion.place(now.sim_time, &mut arms);
    assert_eq!(now.arms, arms);
    assert_eq!(now.hub_radius, motion.hub_radius());
    let table = motion.floor();
    let filling = motion.filling(&arms);
    let mut arm_way = 0f32;
    for (arm, old) in now.arms.iter().zip(&before.arms) {
        for (end, old) in arm.ends.iter().zip(&old.ends) {
            arm_way = arm_way.max((end[0] - old[0]).hypot(end[1] - old[1]));
        }
    }

    let burst = now
        .finale
        .is_some_and(|finale| finale.bursts && finale.elapsed > 1.0);
    for (ball, place) in now.balls.iter().map(|ball| ball.center).enumerate() {
        assert!(place.into_iter().all(f32::is_finite), "step {tick}");
        if burst {
            continue;
        }
        let distance = (place[0] - x).hypot(place[1] - y);
        assert!(
            distance + radius <= limit + 0.02,
            "ball {ball} left the circle in step {tick}: {distance}"
        );
        if now.hub_radius > 0.0 {
            assert!(distance >= now.hub_radius + radius - 0.02);
        }
        if let Some(table) = table {
            assert!(
                place[1] <= table + 0.02,
                "ball {ball} is in the table, {tick}"
            );
        }
        let is_free = now.balls[ball].scale > 0.0 && now.balls[ball].squash == 0.0;
        if let Some([a, b, c]) = filling
            && is_free
        {
            let side = |[ax, ay]: [f32; 2], [bx, by]: [f32; 2]| {
                (bx - ax) * (place[1] - ay) - (by - ay) * (place[0] - ax)
            };
            let sides = [side(a, b), side(b, c), side(c, a)];
            let is_inside =
                sides.iter().all(|&side| side > 0.0) || sides.iter().all(|&side| side < 0.0);
            assert!(!is_inside, "ball {ball} is in the solid middle, {tick}");
        }
        let Some(old) = before.balls.get(ball) else {
            continue;
        };
        let scale = now.balls[ball].scale;
        if old.scale == 0.0 || scale == 0.0 {
            // Nobody sees where a crushed ball is. It comes back small, wherever there is room.
            assert!(
                old.scale > 0.0 || scale < 0.5,
                "ball {ball} popped up, {tick}"
            );
            continue;
        }
        // Squeezed balls may be pushed, but nobody is shot away.
        let way = (place[0] - old.center[0]).hypot(place[1] - old.center[1]);
        let longest = game.max_speed / 60.0 + 2.0 * arm_way + 3.0 * radius;
        assert!(
            way <= longest,
            "ball {ball} jumped by {way} px before step {tick}, {longest} is allowed\n{old:?}\n{:?}",
            now.balls[ball]
        );
    }
}

fn fold(digest: u64, snapshot: &Snapshot) -> u64 {
    let balls = snapshot.balls.iter().flat_map(|ball| {
        let look = [ball.scale, ball.squash, ball.squash_direction, ball.glow];
        ball.center.into_iter().chain(look)
    });
    let arms = snapshot.arms.iter().flat_map(|arm| {
        let ends = arm.ends.into_iter().flatten();
        ends.chain([arm.thickness])
    });
    // How far a press is closed, and its table.
    let part = |material| {
        let mut parts = snapshot.parts.iter();
        parts.find(move |part| part.material == material)
    };
    let table = part(Material::Table).map(|part| match part.shape {
        Shape::Below(height) => height,
        _ => panic!("the table has no other shape"),
    });
    let press =
        part(Material::Face).map_or([-1.0; 2], |face| [face.pressure, table.unwrap_or(-1.0)]);
    balls
        .chain(arms)
        .chain(press)
        .chain([snapshot.hub_radius])
        .map(|number| u64::from(number.to_bits()))
        .chain(snapshot.balls.iter().map(|ball| u64::from(ball.generation)))
        .chain([snapshot.tick, u64::from(snapshot.count)])
        .fold(digest, |hash, bits| {
            (hash ^ bits).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Balls that overlap by more than a tenth of their diameter.
pub fn overlapping_pairs(snapshot: &Snapshot) -> usize {
    let least = 1.8 * snapshot.ball_radius;
    let balls = &snapshot.balls;
    let overlap = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < least;
    (0..balls.len())
        .map(|a| {
            let later = balls[a + 1..].iter();
            later.filter(|b| overlap(balls[a].center, b.center)).count()
        })
        .sum()
}
