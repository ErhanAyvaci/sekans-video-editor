//! Rules of "Top Katlama", seen from the outside: only the events and the pictures count.

mod games;

use games::{Record, change, motions, motions_for, play};
use sekans_config::{
    BurstCondition, Field, GameConfig, ProjectConfig, SpawnRule, SqueezeEffect, styles,
};
use sekans_sim::{EventKind, FINALE_DURATION, Outcome, Simulation, Snapshot};

const FINALE_FRAMES: u64 = (FINALE_DURATION * 60.0) as u64;

#[test]
fn a_wrong_config_is_an_error() {
    let config = change(1, |game| game.ball_radius = f32::NAN);
    let errors = Simulation::from_config(&config).err().unwrap();
    assert_eq!(errors[0].field, Field::BallRadius);
    assert!(Simulation::from_config(&ProjectConfig::default()).is_ok());
}

#[test]
fn the_same_config_gives_the_same_video() {
    for motion in motions() {
        for spawn_rule in SpawnRule::ALL {
            let config = |seed| {
                change(seed, |game| {
                    game.arms = motion.clone();
                    game.spawn_rule = spawn_rule;
                    game.goal = 300;
                    game.time_limit = 12.0;
                })
            };
            let first = play(&config(5));
            assert_eq!(first, play(&config(5)), "{motion:?}, {spawn_rule:?}");
            assert_ne!(first.digest, play(&config(6)).digest);
        }
    }
}

#[test]
fn as_many_large_balls_as_fit_all_find_room() {
    for radius in [12.0, 12.5, 13.0, 16.0, 20.0, 35.0] {
        for arms in motions_for(radius) {
            let config = change(21, |game| {
                (game.ball_radius, game.arms) = (radius, arms.clone());
                game.goal = game.ball_capacity();
                game.max_balls = game.goal;
            });
            let mut simulation = Simulation::from_config(&config).unwrap();
            let (mut now, mut events, mut unseen) = (Snapshot::default(), Vec::new(), Vec::new());
            let ending = loop {
                events.clear();
                simulation.advance_frame(&mut events);
                simulation.snapshot(&mut now);
                if let Some(finale) = &now.finale {
                    break finale.outcome;
                }
                unseen.resize(now.balls.len(), 0);
                for (ball, frames) in now.balls.iter().zip(&mut unseen) {
                    *frames = if ball.scale == 0.0 { *frames + 1 } else { 0 };
                    assert!(*frames < 240, "{radius} px, {arms:?}, {} s", now.sim_time);
                }
            };
            assert_eq!(ending, Outcome::GoalReached, "{radius} px, {arms:?}");
        }
    }
}

#[test]
fn settings_that_change_nothing_do_not_matter() {
    let play = |speed| {
        play(&change(3, |game| {
            game.arms.set("count", 0u32);
            game.arms.set("speed", speed);
            game.time_limit = 6.0;
        }))
    };
    assert_eq!(play(0.8), play(1e30));
}

#[test]
fn the_default_goal_is_within_reach() {
    let reached = (26..=27).filter(|&seed| {
        let record = play(&change(seed, |_| {}));
        record.outcome == Outcome::GoalReached && record.count == 1000
    });
    assert!(reached.count() >= 1);
}

#[test]
fn every_motion_reaches_the_default_goal() {
    for motion in motions() {
        let reaches = |seed| {
            let record = play(&change(seed, |game| game.arms = motion.clone()));
            (record.outcome, record.count) == (Outcome::GoalReached, 1000)
        };
        assert!((1..=3).any(reaches), "{motion:?}");
    }
}

#[test]
fn squeezed_balls_leave_the_picture_only_for_a_moment() {
    let squeezing = motions().filter(|arms| arms.style().squeezes);
    // With the long time the arms wait open, and nothing may be caught meanwhile.
    let motions = squeezing.flat_map(|arms| {
        let mut slow = arms.clone();
        slow.set("duration", 7.0);
        [arms, slow]
    });
    for motion in motions {
        for effect in SqueezeEffect::ALL {
            let config = change(2, |game| {
                game.arms = motion.clone();
                game.squeeze_effect = effect;
            });
            let mut simulation = Simulation::from_config(&config).unwrap();
            let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
            // For how many frames each ball has been invisible.
            let mut hidden: Vec<u32> = Vec::new();
            let mut swells = false;
            loop {
                simulation.advance_frame(&mut events);
                simulation.snapshot(&mut snapshot);
                if snapshot.finale.is_some() {
                    break;
                }
                hidden.resize(snapshot.balls.len(), 0);
                for (ball, frames) in snapshot.balls.iter().zip(&mut hidden) {
                    *frames = if ball.scale == 0.0 { *frames + 1 } else { 0 };
                    // Arms are closed for a part of two seconds, and then the crowd leaves.
                    assert!(*frames < 120, "{motion:?}, {effect:?}");
                    swells |= ball.scale > 1.0;
                    assert!((0.0..=1.8).contains(&ball.scale));
                    assert!((0.0..=1.0).contains(&ball.squash));
                    assert!((0.0..=1.0).contains(&ball.glow));
                }
                // Most of the balls are always there to be seen.
                let gone = hidden.iter().filter(|&&frames| frames > 0).count();
                assert!(
                    gone <= 20 + snapshot.balls.len() / 4,
                    "{gone} of {}, {motion:?}, {effect:?}",
                    snapshot.balls.len()
                );
            }
            assert_eq!(swells, effect == SqueezeEffect::Swell);
        }
    }
}

#[test]
fn few_balls_stay_on_top_of_the_plate_of_a_press() {
    let press = styles::find("press").unwrap();
    let mut worst = 0.0f32;
    for seed in 1..=3 {
        // Starts with a press from the top.
        let config = change(seed, |game| {
            game.ball_radius = 9.0;
            game.arms.change_style(press, 9.0);
        });
        let mut simulation = Simulation::from_config(&config).unwrap();
        let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
        let GameConfig::BallMultiplier(game) = &config.mode;
        let period = f64::from(game.arms.number("duration"));
        let mut round = 0;
        while !simulation.is_finished() {
            simulation.advance_frame(&mut events);
            simulation.snapshot(&mut snapshot);
            // The plate starts to come down 0.3 s after the beginning of each round.
            let now = ((snapshot.sim_time - 0.3) / period).floor() as i32;
            if snapshot.finale.is_some() || now == round {
                continue;
            }
            round = now;
            let ([left, right], half) = (snapshot.arms[0].ends, snapshot.arms[0].thickness / 2.0);
            let columns = left[0] - half..=right[0] + half;
            let above = snapshot.balls.iter().map(|ball| ball.center);
            let above = above.filter(|[x, y]| *y < left[1] && columns.contains(x));
            if snapshot.count >= 100 {
                worst = worst.max(above.count() as f32 / snapshot.count as f32);
            }
        }
    }
    assert!(worst > 0.0 && worst <= 0.15, "{worst}");
}

#[test]
fn reaching_the_goal_ends_the_game() {
    for spawn_rule in SpawnRule::ALL {
        let record = play(&change(2, |game| {
            game.spawn_rule = spawn_rule;
            game.goal = 200;
            game.max_balls = 200;
        }));
        assert_eq!(record.outcome, Outcome::GoalReached);
        // Not one more, although the last hits may ask for several.
        assert_eq!((record.count, record.most_balls), (200, 200));
        let goal = record.only(EventKind::Goal);
        let finale = record.only(EventKind::Finale);
        assert_eq!(goal.event.tick, finale.event.tick);
        assert_eq!(finale.event.count, 200);
        // The frame of the goal is completed first.
        let finale_frame = (finale.video_time * 60.0 - 1e-6).ceil() as u64;
        assert_eq!(record.finale_frame, finale_frame);
        assert_eq!(record.frames, finale_frame + FINALE_FRAMES);
    }
}

#[test]
fn the_end_of_the_time_ends_the_game() {
    for time_limit in [5.0, 7.3] {
        let record = play(&change(1, |game| game.time_limit = time_limit));
        assert_eq!(record.outcome, Outcome::TimeUp);
        assert!((1..1000).contains(&record.count));
        assert!(record.times(EventKind::Goal).is_empty());
        let finale = record.only(EventKind::Finale);
        assert!((finale.video_time - f64::from(time_limit)).abs() < 1e-5);
        let playing = (time_limit * 60.0).round() as u64;
        assert_eq!(record.finale_frame, playing);
        assert_eq!(record.frames, playing + FINALE_FRAMES);
    }
}

#[test]
fn nothing_multiplies_during_the_finale() {
    let record = play(&change(2, |game| {
        game.goal = 300;
        game.burst_condition = BurstCondition::GoalReached;
    }));
    let finale = record.only(EventKind::Finale);
    let after: Vec<_> = record
        .events
        .iter()
        .filter(|timed| timed.event.tick > finale.event.tick)
        .collect();
    assert!(after.iter().all(|timed| timed.event.count == 300));
    assert!(
        after
            .iter()
            .all(|timed| timed.event.kind != EventKind::Spawn)
    );
    // The balls still move, until they burst one second later.
    assert!(
        after
            .iter()
            .any(|timed| timed.event.kind == EventKind::WallHit)
    );
    let burst = record.only(EventKind::Burst);
    let start = record.finale_frame as f64 / 60.0 + 1.0;
    assert!(burst.video_time > start && burst.video_time <= start + 1.0 / 60.0);
    assert_eq!(after.last().unwrap().event.kind, EventKind::Burst);
}

#[test]
fn the_balls_burst_only_if_the_condition_is_met() {
    use BurstCondition::{CircleFull, GoalReached};
    // 1120 balls of the usual size fit beside the arms.
    for (goal, time_limit, condition, outcome, bursts) in [
        (1000, 60.0, CircleFull, Outcome::GoalReached, true),
        (300, 60.0, CircleFull, Outcome::GoalReached, false),
        (300, 60.0, GoalReached, Outcome::GoalReached, true),
        // Not even the easier condition counts when the time is up.
        (1000, 5.0, CircleFull, Outcome::TimeUp, false),
        (1000, 5.0, GoalReached, Outcome::TimeUp, false),
    ] {
        let record = play(&change(2, |game| {
            game.goal = goal;
            game.time_limit = time_limit;
            game.burst_condition = condition;
        }));
        let name = format!("{goal}, {time_limit}, {condition:?}");
        assert_eq!((record.outcome, record.bursts), (outcome, bursts), "{name}");
        let events = record.times(EventKind::Burst);
        assert_eq!(events.len(), usize::from(bursts), "{name}");
        // Both take equally long.
        assert_eq!(record.frames, record.finale_frame + FINALE_FRAMES);
    }
}

#[test]
fn a_calm_finale_leaves_everything_in_its_place() {
    for motion in motions() {
        let config = change(2, |game| {
            game.arms = motion.clone();
            game.goal = 200;
        });
        let mut simulation = Simulation::from_config(&config).unwrap();
        let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
        let mut start = None;
        while !simulation.is_finished() {
            simulation.advance_frame(&mut events);
            simulation.snapshot(&mut snapshot);
            let Some(finale) = snapshot.finale else {
                continue;
            };
            assert!(!finale.bursts, "from the first frame on");
            assert_eq!(snapshot.count, 200);
            let start = *start.get_or_insert(snapshot.sim_time);
            // Slow motion until the end, without a jump in speed.
            let passed = snapshot.sim_time - start;
            assert!((passed - f64::from(finale.elapsed) / 4.0).abs() < 1e-4);
            for ball in &snapshot.balls {
                let [x, y] = ball.center;
                assert!((x - 540.0).hypot(y - 800.0) <= 400.0, "{motion:?}");
            }
        }
        assert!(start.is_some());
        let kinds = events.iter().map(|timed| timed.event.kind);
        assert!(!kinds.clone().any(|kind| kind == EventKind::Burst));
        assert_eq!(kinds.filter(|kind| *kind == EventKind::Finale).count(), 1);
    }
}

#[test]
fn nothing_rains_back_into_the_picture() {
    for gravity in [0.0, 900.0, 3000.0] {
        for seed in 1..=3 {
            let config = change(seed, |game| {
                game.gravity = gravity;
                game.spawn_rule = SpawnRule::PlusThree;
                game.initial_balls = 50;
                game.min_impact_speed = 20.0;
                game.goal = 600;
                game.burst_condition = BurstCondition::GoalReached;
                game.time_limit = 60.0;
            });
            let mut simulation = Simulation::from_config(&config).unwrap();
            let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
            let mut before: Vec<[f32; 2]> = Vec::new();
            let mut fallen = 0;
            while !simulation.is_finished() {
                simulation.advance_frame(&mut events);
                simulation.snapshot(&mut snapshot);
                if snapshot.finale.is_none_or(|finale| finale.elapsed <= 1.0) {
                    continue;
                }
                let is_seen = |[x, y]: [f32; 2]| (0.0..1080.0).contains(&x) && y >= 0.0;
                let now: Vec<_> = snapshot.balls.iter().map(|ball| ball.center).collect();
                for (old, new) in before.iter().zip(&now) {
                    fallen += usize::from(!is_seen(*old) && is_seen(*new));
                }
                before = now;
            }
            assert!(snapshot.finale.unwrap().bursts, "{gravity}, {seed}");
            assert_eq!(fallen, 0, "{gravity}, {seed}");
            let seen = before
                .iter()
                .filter(|[x, y]| (0.0..1080.0).contains(x) && (0.0..1920.0).contains(y));
            let seen = seen.count();
            assert!(seen <= 6, "{gravity}, {seed}: {seen} of 600 are left");
        }
    }
}

#[test]
fn the_balls_burst_out_of_the_picture() {
    // A slow limit for the game must not hold them back.
    for (max_speed, gravity) in [(1600.0, 900.0), (200.0, 900.0), (2500.0, 0.0)] {
        let config = change(2, |game| {
            game.max_speed = max_speed;
            game.gravity = gravity;
            // Slow balls have to multiply as well.
            game.min_impact_speed = 20.0;
            game.initial_balls = 50;
            game.goal = 300;
            game.time_limit = 60.0;
            game.burst_condition = BurstCondition::GoalReached;
        });
        let mut simulation = Simulation::from_config(&config).unwrap();
        let mut snapshot = Snapshot::default();
        let mut events = Vec::new();
        let mut overlaps = Vec::new();
        while !simulation.is_finished() {
            simulation.advance_frame(&mut events);
            simulation.snapshot(&mut snapshot);
            if snapshot.finale.is_some_and(|finale| finale.elapsed > 1.0) {
                overlaps.push(games::overlapping_pairs(&snapshot));
            }
        }
        let balls = snapshot.balls.len();
        assert_eq!(balls, 300);
        let seen = snapshot
            .balls
            .iter()
            .filter(|ball| {
                let [x, y] = ball.center;
                (0.0..1080.0).contains(&x) && (0.0..1920.0).contains(&y)
            })
            .count();
        assert!(seen * 10 <= balls, "{seen} of {balls} are left");
        // They fly apart instead of through each other.
        let most = overlaps.iter().skip(12).max().unwrap();
        assert!(*most * 20 <= balls, "{overlaps:?} of {balls} overlap");
    }
}

#[test]
fn a_ball_that_lies_at_the_wall_does_not_multiply() {
    let record = play(&change(1, |game| {
        game.bounce = 0.0;
        game.min_impact_speed = 0.0;
        game.ball_cooldown = 0.05;
        game.arms.set("count", 0u32);
        game.time_limit = 40.0;
    }));
    // The first fall counts, and a few hops because the children have a different speed.
    let spawns = record.times(EventKind::Spawn);
    assert!((1..20).contains(&spawns.len()), "{}", spawns.len());
    assert!(spawns.iter().all(|&time| time < 10.0), "{spawns:?}");
    // Lying balls are silent as well.
    let late = record.events.iter().filter(|timed| {
        (15.0..40.0).contains(&timed.video_time)
            && !matches!(timed.event.kind, EventKind::Finale | EventKind::Burst)
    });
    assert_eq!(late.count(), 0);
}

#[test]
fn slow_hits_do_not_multiply() {
    let record = play(&change(1, |game| {
        game.max_speed = 400.0;
        game.min_impact_speed = 401.0;
        game.time_limit = 10.0;
    }));
    assert_eq!(record.count, 1);
    assert!(!record.times(EventKind::WallHit).is_empty());
}

#[test]
fn a_ball_multiplies_once_per_cooldown() {
    // Without arms, one ball falls and its children do the same at almost the same time.
    let record = play(&change(4, |game| {
        game.arms.set("count", 0u32);
        game.ball_cooldown = 2.0;
        game.max_speed = 2500.0;
        game.gravity = 3000.0;
        game.bounce = 1.0;
        game.time_limit = 11.0;
    }));
    let finale = record.only(EventKind::Finale);
    // All balls together at most double per cooldown.
    assert!(finale.event.count <= 1 << 6, "{}", finale.event.count);
    assert!(finale.event.count > 8, "{}", finale.event.count);
}

#[test]
fn a_hit_adds_as_many_balls_as_the_rule_says() {
    for (spawn_rule, births) in [
        (SpawnRule::PlusOne, 1),
        (SpawnRule::PlusTwo, 2),
        (SpawnRule::PlusThree, 3),
        (SpawnRule::DoubleTotal, 1),
    ] {
        let record = play(&change(1, |game| {
            game.spawn_rule = spawn_rule;
            game.ball_cooldown = 0.5;
            game.time_limit = 6.0;
        }));
        let first = record.times(EventKind::Spawn)[0];
        let family = record.times(EventKind::Spawn);
        let family = family.iter().filter(|&&time| time < first + 0.3);
        assert_eq!(family.count(), births, "{spawn_rule:?}");
    }
}

#[test]
fn doubling_waits_for_its_cooldown() {
    for motion in motions() {
        for seed in 1..=3 {
            let record = play(&change(seed, |game| {
                game.arms = motion.clone();
                game.spawn_rule = SpawnRule::DoubleTotal;
                game.goal = 512;
                game.ball_cooldown = 0.05;
                // Late, so that there is something to see before.
                for (setting, _) in motion.iter() {
                    match setting.id {
                        "duration" => game.arms.set("duration", 10.0),
                        "length" => game.arms.set("length", 60.0),
                        _ => {}
                    }
                }
            }));
            // The balls of one doubling follow each other quickly.
            let mut starts = Vec::new();
            let mut sizes: Vec<usize> = Vec::new();
            let mut last = f64::MIN;
            // Squeezed balls multiply on their own, and children wait for them.
            let squeeze = record.times(EventKind::Squeeze).first().copied();
            let mut times = record.times(EventKind::Spawn);
            times.retain(|&time| squeeze.is_none_or(|squeeze| time < squeeze));
            for time in times {
                if time - last > 0.3 {
                    starts.push(time);
                    sizes.push(0);
                }
                *sizes.last_mut().unwrap() += 1;
                last = time;
            }
            assert!(
                starts.windows(2).all(|pair| pair[1] - pair[0] >= 0.99),
                "{motion:?}, {seed}: {starts:?}, {sizes:?}"
            );
            if motion.style().id == "spin" {
                assert_eq!(sizes, [1, 2, 4, 8, 16, 32, 64, 128, 256]);
            }
        }
    }
}

#[test]
fn round_numbers_are_milestones() {
    let record = play(&change(2, |game| {
        game.spawn_rule = SpawnRule::PlusThree;
        game.goal = 500;
    }));
    let milestones: Vec<_> = record
        .events
        .iter()
        .filter_map(|timed| match timed.event.kind {
            EventKind::Milestone(number) => {
                assert_eq!(timed.event.count, number);
                Some(number)
            }
            _ => None,
        })
        .collect();
    // The goal is celebrated on its own.
    assert_eq!(milestones, [10, 50, 100, 250]);
}

#[test]
fn events_tell_strength_and_count() {
    let record: Record = play(&change(2, |game| game.goal = 300));
    let mut count = 1;
    for timed in &record.events {
        let event = timed.event;
        if event.kind == EventKind::Spawn {
            count += 1;
        }
        assert_eq!(event.count, count);
        assert!((0.0..=1.0).contains(&event.intensity));
        if event.kind == EventKind::WallHit {
            let [x, y] = event.position;
            let distance = (x - 540.0).hypot(y - 800.0);
            assert!((distance - 400.0).abs() < 1.0, "{distance}");
        }
    }
    for kind in [EventKind::WallHit, EventKind::BladeHit, EventKind::BallHit] {
        assert!(!record.times(kind).is_empty(), "{kind:?}");
    }
}

#[test]
fn colors_follow_the_generations() {
    let config = change(2, |game| game.goal = 100);
    let mut simulation = Simulation::from_config(&config).unwrap();
    let (mut snapshot, mut events) = (Snapshot::default(), Vec::new());
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
    }
    simulation.snapshot(&mut snapshot);
    let generations: Vec<_> = snapshot.balls.iter().map(|ball| ball.generation).collect();
    assert_eq!(generations[..2], [0, 1]);
    // Everyone but the first has a parent that came earlier.
    for (ball, &generation) in generations.iter().enumerate().skip(1) {
        assert!(generations[..ball].contains(&(generation - 1)));
    }
}

#[test]
fn a_minute_with_every_motion() {
    for motion in motions() {
        let record = play(&change(3, |game| {
            game.arms = motion.clone();
            // Never reached, so the balls are watched for the whole time.
            game.ball_radius = 8.0;
            game.arms.renew(styles::BALL_RADIUS, 8.0);
            game.max_balls = game.ball_capacity();
            game.goal = game.max_balls;
            game.ball_cooldown = 2.0;
            game.time_limit = 60.0;
        }));
        assert!(record.count > 100, "{motion:?}: {}", record.count);
    }
}
