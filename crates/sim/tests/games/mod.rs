//! Plays whole games and checks in every frame what must always be true.
//! Not every test file uses all of it.
#![allow(dead_code)]

use sekans_config::{BallMultiplierConfig, BladeMotion, GameConfig, PressDirection, ProjectConfig};
use sekans_sim::{Arena, EventKind, Outcome, Simulation, Snapshot, TimedEvent};

/// What is left of a game.
#[derive(Debug, PartialEq)]
pub struct Record {
    pub events: Vec<TimedEvent>,
    /// Depends on every number of every snapshot.
    pub digest: u64,
    pub frames: u64,
    pub finale_frame: u64,
    pub outcome: Outcome,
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

/// Every way in which the arms can move.
pub const MOTIONS: [(BladeMotion, PressDirection); 5] = [
    (BladeMotion::Spin, PressDirection::FromTop),
    (BladeMotion::Opposed, PressDirection::FromTop),
    (BladeMotion::Scissors, PressDirection::FromTop),
    (BladeMotion::Press, PressDirection::FromTop),
    (BladeMotion::Press, PressDirection::FromSides),
];

/// Chooses a motion with the size that the arms usually have there.
pub fn set_motion(game: &mut BallMultiplierConfig, motion: (BladeMotion, PressDirection)) {
    (game.blade_motion, game.press_direction) = motion;
    game.blade_length = game.default_blade_length();
    game.blade_thickness = game.default_blade_thickness();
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
    let mut finale_frame = None;
    let mut most_balls = 0;
    loop {
        simulation.snapshot(&mut snapshot);
        check(&snapshot, &before, game);
        digest = fold(digest, &snapshot);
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
        frames: simulation.frame(),
        finale_frame: finale_frame.unwrap(),
        outcome: finale.outcome,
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

    let is_spin = game.blade_motion == BladeMotion::Spin;
    let has_table =
        game.blade_motion == BladeMotion::Press && game.press_direction == PressDirection::FromTop;
    let arms = match game.blade_motion {
        BladeMotion::Spin => game.blade_count,
        _ if has_table => 1,
        _ => 2,
    };
    let table = now.press.and_then(|press| press.table);
    assert_eq!(table.is_some(), has_table);
    assert_eq!(now.press.is_some(), game.blade_motion == BladeMotion::Press);
    assert_eq!(now.arms.len(), arms as usize);
    assert_eq!(now.blades.count, if is_spin { arms } else { 0 });
    let mut arm_way = 0f32;
    for (arm, old) in now.arms.iter().zip(&before.arms) {
        for (end, old) in arm.ends.iter().zip(&old.ends) {
            arm_way = arm_way.max((end[0] - old[0]).hypot(end[1] - old[1]));
        }
    }

    let burst = now.finale.is_some_and(|finale| finale.elapsed > 1.0);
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
    let press = snapshot.press.map_or([-1.0; 2], |press| {
        [press.closed, press.table.unwrap_or(-1.0)]
    });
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
