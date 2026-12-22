//! Behavior of the physics in short, simple situations.

mod common;

use common::{Motion, NO_ARMS, NORMAL, PRESS, SCISSORS, Scene, TURNING};
use sekans_config::limits;
use sekans_sim::physics::{Arm, Obstacle, World, WorldSettings};
use sekans_sim::{Arena, StepRate};

const CIRCLE_ONLY: WorldSettings = WorldSettings {
    hub_radius: 0.0,
    floor: None,
    ..NORMAL
};
const WEIGHTLESS: WorldSettings = WorldSettings {
    gravity: 0.0,
    bounce: 1.0,
    ..CIRCLE_ONLY
};
const X: f32 = Arena::STANDARD.center[0];
const Y: f32 = Arena::STANDARD.center[1];

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn speed(world: &World, ball: usize) -> f32 {
    distance(world.velocity(ball), [0.0, 0.0])
}

fn step_until_impact(scene: &mut Scene) {
    while scene.world.impacts().is_empty() {
        assert!(scene.world.tick() < 1000, "nothing was hit");
        scene.step();
    }
}

/// Energy per unit of mass, measured from the lowest place in the circle.
fn energy(world: &World, settings: &WorldSettings) -> f64 {
    let ground = Y + Arena::STANDARD.radius - settings.ball_radius;
    (0..world.len())
        .map(|ball| {
            let motion = 0.5 * f64::from(speed(world, ball)).powi(2);
            motion + f64::from(settings.gravity) * f64::from(ground - world.center(ball)[1])
        })
        .sum()
}

/// Largest overlap of two balls as a share of their diameter.
fn deepest_overlap(world: &World, settings: &WorldSettings) -> f32 {
    let mut closest = f32::MAX;
    for a in 0..world.len() {
        for b in a + 1..world.len() {
            closest = closest.min(distance(world.center(a), world.center(b)));
        }
    }
    1.0 - closest / (2.0 * settings.ball_radius)
}

#[test]
fn the_step_rate_is_the_slowest_that_is_fine_enough() {
    let (slow, fast) = (*limits::MAX_SPEED.start(), *limits::MAX_SPEED.end());
    for max_speed in [slow, 960.0, 1600.0, fast] {
        for ball_radius in [4.0, 6.0, 9.0, 18.0, 40.0] {
            let settings = WorldSettings {
                max_speed,
                ball_radius,
                ..NORMAL
            };
            let fits = |rate: StepRate| max_speed * rate.dt() <= 0.8 * ball_radius;
            let rate = settings.step_rate();
            assert!(fits(rate), "{max_speed} px/s, {ball_radius} px");
            for slower in StepRate::ALL {
                assert!(slower.hz() >= rate.hz() || !fits(slower));
            }
        }
    }
    let rate = |max_speed, ball_radius| {
        let settings = WorldSettings {
            max_speed,
            ball_radius,
            ..NORMAL
        };
        settings.step_rate()
    };
    assert_eq!(rate(1600.0, 9.0), StepRate::Hz240);
    assert_eq!(rate(2500.0, 9.0), StepRate::Hz480);
    assert_eq!(rate(2500.0, 4.0), StepRate::Hz960);
    assert_eq!(rate(1600.0, 2.0), StepRate::Hz1920);
    assert_eq!(rate(2500.0, 2.0), StepRate::Hz1920);
}

#[test]
fn the_same_run_ends_in_the_same_state() {
    for (settings, motion) in [(NORMAL, TURNING), (NORMAL, SCISSORS), (CIRCLE_ONLY, PRESS)] {
        let digest = |seed| {
            let mut scene = Scene::new(settings.clone(), motion);
            scene.scatter(200, 800.0, seed);
            scene.run(5.0);
            scene.world.digest()
        };
        assert_eq!(digest(1), digest(1));
        assert_ne!(digest(1), digest(2));
    }
}

#[test]
fn a_ball_keeps_its_share_of_the_speed() {
    let mut scene = Scene::new(CIRCLE_ONLY, NO_ARMS);
    scene.world.add_ball([X, Y], [0.0, 0.0]);
    step_until_impact(&mut scene);
    let impact = scene.world.impacts()[0];
    assert_eq!((impact.ball, impact.obstacle), (0, Obstacle::Wall));
    assert!(distance(impact.position, [X, Y + 400.0]) < 0.01);
    // Free fall over 391 px, and at most one step deeper.
    let expected = (2.0f32 * 900.0 * 391.0).sqrt();
    assert!((impact.speed - expected).abs() < 5.0, "{}", impact.speed);
    let after = scene.world.velocity(0);
    assert!((after[1] + 0.9 * expected).abs() < 1.0, "{after:?}");
}

#[test]
fn full_bounce_does_not_create_energy() {
    let settings = WorldSettings {
        bounce: 1.0,
        // Not reached, because the limit takes energy out.
        max_speed: 2500.0,
        ..CIRCLE_ONLY
    };
    for (balls, seconds) in [(1, 60), (30, 30), (300, 20)] {
        let mut scene = Scene::new(settings.clone(), NO_ARMS);
        scene.scatter(balls, 300.0, 4);
        // The balls start inside of each other; gliding apart is not what is measured.
        scene.run(1.0);
        let start = energy(&scene.world, &settings);
        for second in 0..seconds {
            scene.run(1.0);
            let share = energy(&scene.world, &settings) / start;
            assert!(share < 1.0005, "{balls} balls, second {second}: {share}");
            // Nor does it get lost.
            assert!(share > 0.9995, "{balls} balls, second {second}: {share}");
        }
    }
}

#[test]
fn a_pile_comes_to_rest() {
    let mut scene = Scene::new(CIRCLE_ONLY, NO_ARMS);
    scene.scatter(300, 300.0, 5);
    scene.run(15.0);
    assert!(deepest_overlap(&scene.world, &CIRCLE_ONLY) < 0.03);

    let balls = 0..scene.world.len();
    let places =
        |world: &World| -> Vec<_> { balls.clone().map(|ball| world.center(ball)).collect() };
    let mut before = places(&scene.world);
    let mut way = 0.0;
    for _ in 0..60 {
        scene.run(1.0 / 60.0);
        assert_eq!(scene.world.impacts(), []);
        let now = places(&scene.world);
        way += before
            .iter()
            .zip(&now)
            .map(|(&a, &b)| distance(a, b))
            .sum::<f32>();
        before = now;
    }
    let mean = way / 60.0 / balls.len() as f32;
    assert!(mean < 0.25, "{mean} px per frame");
}

#[test]
fn a_lying_ball_is_no_impact() {
    let settings = WorldSettings {
        bounce: 0.0,
        ..CIRCLE_ONLY
    };
    let mut scene = Scene::new(settings, NO_ARMS);
    scene.world.add_ball([X, Y], [0.0, 0.0]);
    let mut impacts = 0;
    for _ in 0..240 * 5 {
        scene.step();
        impacts += scene.world.impacts().len();
    }
    assert_eq!(impacts, 1);
    assert!(speed(&scene.world, 0) < 0.1);
    assert!(distance(scene.world.center(0), [X, Y + 391.0]) < 0.1);
}

#[test]
fn a_turning_arm_passes_its_speed_on() {
    let motion = Motion::Turning {
        count: 1,
        speed: 2.0,
        length: 340.0,
        thickness: 16.0,
    };
    let mut scene = Scene::new(WEIGHTLESS, motion);
    // Angles grow clockwise on screen, so the arm comes from above.
    scene.world.add_ball([X + 200.0, Y + 60.0], [0.0, 0.0]);
    step_until_impact(&mut scene);
    let impact = scene.world.impacts()[0];
    assert_eq!(impact.obstacle, Obstacle::Arm(0));
    // The arm touches at this distance from the center, along its middle line.
    let place = distance(scene.world.center(0), [X, Y]);
    let along = (place * place - 17.0 * 17.0).sqrt();
    let expected = 2.0 * along;
    assert!((impact.speed - expected).abs() < 2.0, "{}", impact.speed);
    assert!((speed(&scene.world, 0) - 2.0 * expected).abs() < 4.0);
}

#[test]
fn a_shifting_arm_passes_its_speed_on() {
    let arm = |tick: u32| {
        let x = X - 100.0 + 300.0 * tick as f32 / 240.0;
        [Arm {
            ends: [[x, Y - 100.0], [x, Y + 100.0]],
            thickness: 16.0,
        }]
    };
    let mut world = World::new(WEIGHTLESS, &arm(0));
    world.add_ball([X, Y + 50.0], [0.0, 0.0]);
    let mut tick = 0;
    while world.impacts().is_empty() {
        assert!(tick < 1000, "nothing was hit");
        tick += 1;
        world.step(&arm(tick));
    }
    let impact = world.impacts()[0];
    assert_eq!(impact.obstacle, Obstacle::Arm(0));
    assert!((impact.speed - 300.0).abs() < 0.1, "{}", impact.speed);
    let [x, y] = world.velocity(0);
    assert!((x - 600.0).abs() < 0.2 && y.abs() < 0.1, "{x}, {y}");
}

#[test]
fn a_squeezed_ball_touches_both_arms() {
    // Closes to exactly the size of the ball.
    let motion = Motion::Press {
        half_length: 220.0,
        thickness: 16.0,
        gap: 34.0,
        period: 2.0,
    };
    let settings = WorldSettings {
        bounce: 0.5,
        ..WEIGHTLESS
    };
    let mut scene = Scene::new(settings, motion);
    scene.world.add_ball([X + 30.0, Y], [0.0, 0.0]);
    let mut both = 0;
    for _ in 0..240 {
        scene.step();
        let arms: Vec<_> = scene.world.arm_contacts().collect();
        both += u32::from(arms == [(0, 0), (0, 1)]);
    }
    assert!(both > 0);
    assert!(distance(scene.world.center(0), [X, Y]) < 5.0);
}

#[test]
fn closing_scissors_do_not_shoot_balls_away() {
    // Close at full speed and stop suddenly. The place where a ball fits between the arms then
    // moves outwards by up to 60 px per step.
    let arms = |tick: u32| {
        let half = (1.5 - 3.0 * tick as f32 / 240.0).max(0.06);
        [-half, half].map(|angle| Arm {
            ends: [[X, Y], [X + 340.0 * angle.sin(), Y + 340.0 * angle.cos()]],
            thickness: 16.0,
        })
    };
    let settings = WorldSettings {
        max_speed: 400.0,
        ..NORMAL
    };
    let mut world = World::new(settings, &arms(0));
    world.add_ball([X, Y + 60.0], [0.0, 0.0]);
    let mut before = world.center(0);
    for tick in 1..=240 {
        world.step(&arms(tick));
        let now = world.center(0);
        let way = distance(before, now);
        // The ball itself moves up to 1.7 px per step, the tips of the arms 4.3 px.
        assert!(way < 12.0, "{way} px in step {tick}");
        before = now;
    }
    // It stays between the arms.
    let [x, y] = [before[0] - X, before[1] - Y];
    assert!(x.abs() < y * 0.06f32.tan(), "{x}, {y}");
}

#[test]
fn arms_that_close_completely_do_no_harm() {
    // Leaves no place at all for the balls between them.
    let motion = Motion::Press {
        half_length: 300.0,
        thickness: 40.0,
        gap: 0.0,
        period: 1.0,
    };
    let mut scene = Scene::new(CIRCLE_ONLY, motion);
    scene.scatter(200, 300.0, 6);
    for _ in 0..240 * 5 {
        scene.step();
        for ball in 0..200 {
            assert!(distance(scene.world.center(ball), [X, Y]) <= 391.01);
            assert!(speed(&scene.world, ball) <= 1600.1);
        }
    }
}

#[test]
fn balls_at_the_same_place_come_apart() {
    let run = || {
        let mut scene = Scene::new(WEIGHTLESS, NO_ARMS);
        for _ in 0..12 {
            scene.world.add_ball([X, Y], [0.0, 0.0]);
        }
        scene.run(1.0);
        scene.world
    };
    let world = run();
    assert!(deepest_overlap(&world, &WEIGHTLESS) < 0.02);
    // They glide apart without being shot away.
    for ball in 0..world.len() {
        assert!(distance(world.center(ball), [X, Y]) < 60.0);
        assert!(speed(&world, ball) < 1.0);
    }
    assert_eq!(world.digest(), run().digest());
}

#[test]
fn a_new_ball_is_put_where_it_fits() {
    let mut scene = Scene::new(NORMAL, TURNING);
    // Outside, in the middle, on an arm, between two arms close to the hub.
    let wishes = [
        [X + 900.0, Y - 300.0],
        [X, Y],
        [X + 200.0, Y + 1.0],
        [X + 30.0, Y + 15.0],
    ];
    for wish in wishes {
        assert!(scene.world.add_ball(wish, [0.0, 0.0]));
    }
    let places = [0, 1, 2, 3].map(|ball| scene.world.center(ball));
    for place in places {
        let distance = distance(place, [X, Y]);
        assert!((45.0 - 0.01..=391.0 + 0.01).contains(&distance));
        for arm in scene.arms() {
            let [dx, dy] = [0, 1].map(|axis| (arm.ends[1][axis] - arm.ends[0][axis]) / 340.0);
            let (x, y) = (place[0] - X, place[1] - Y);
            let along = (dx * x + dy * y).clamp(0.0, 340.0);
            assert!((x - along * dx).hypot(y - along * dy) >= 17.0 - 0.01);
        }
    }
    assert!((places[2][0] - X - 200.0).abs() < 0.01);
    assert!((places[2][1] - Y - 17.0).abs() < 0.01);
}

#[test]
fn there_is_never_a_ball_too_many() {
    let settings = WorldSettings {
        max_balls: 3,
        ..NORMAL
    };
    let mut scene = Scene::new(settings, TURNING);
    let added = [(); 5].map(|()| scene.world.add_ball([X, Y + 200.0], [0.0, 0.0]));
    assert_eq!(added, [true, true, true, false, false]);
    assert_eq!(scene.world.len(), 3);
}

#[test]
fn balls_bounce_off_the_hub() {
    let mut scene = Scene::new(NORMAL, NO_ARMS);
    scene.world.add_ball([X, Y - 200.0], [0.0, 0.0]);
    step_until_impact(&mut scene);
    assert_eq!(scene.world.impacts()[0].obstacle, Obstacle::Hub);
    assert!(scene.world.velocity(0)[1] < -400.0);
}

#[test]
fn balls_lie_on_the_floor() {
    let floor = Y + 300.0;
    let settings = WorldSettings {
        floor: Some(floor),
        hub_radius: 0.0,
        ..NORMAL
    };
    let mut scene = Scene::new(settings.clone(), NO_ARMS);
    scene.world.add_ball([X, Y], [0.0, 0.0]);
    step_until_impact(&mut scene);
    assert_eq!(scene.world.impacts()[0].obstacle, Obstacle::Floor);
    assert!(scene.world.velocity(0)[1] < -400.0);
    // Below the floor there is no room, not even for a new ball.
    scene.world.add_ball([X + 50.0, Y + 390.0], [0.0, 0.0]);
    assert!(scene.world.center(1)[1] <= floor - settings.ball_radius);
    // A crowd fills the corners between floor and circle.
    for number in 0..200u8 {
        let x = X + 2.0 * f32::from(number) - 200.0;
        scene.world.add_ball([x, Y + 100.0], [600.0, 600.0]);
    }
    for _ in 0..20 * scene.world.step_rate().hz() {
        scene.step();
        for ball in 0..scene.world.len() {
            let place = scene.world.center(ball);
            assert!(place[1] <= floor - settings.ball_radius + 0.01, "{place:?}");
            let limit = 400.0 - settings.ball_radius + 0.01;
            assert!(distance(place, [X, Y]) <= limit, "{place:?}");
        }
    }
    // Everything has come to rest.
    let fastest = (0..scene.world.len())
        .map(|ball| speed(&scene.world, ball))
        .fold(0.0, f32::max);
    assert!(fastest < 20.0, "{fastest} px/s");
}

#[test]
fn a_plate_that_comes_down_does_not_shoot_balls_away() {
    let settings = WorldSettings {
        floor: Some(Y + 300.0),
        hub_radius: 0.0,
        ..NORMAL
    };
    // Down to 10 px above the floor, less than a ball needs, within half a second.
    let plate = |time: f32| {
        let bottom = (Y + 100.0 + 400.0 * time).min(Y + 290.0);
        [Arm {
            ends: [[X - 200.0, bottom - 20.0], [X + 200.0, bottom - 20.0]],
            thickness: 40.0,
        }]
    };
    let mut world = World::new(settings.clone(), &plate(0.0));
    for number in 0..20u8 {
        world.add_ball(
            [X - 190.0 + 20.0 * f32::from(number), Y + 285.0],
            [0.0, 0.0],
        );
    }
    let dt = world.step_rate().dt();
    for tick in 1..=world.step_rate().hz() {
        let before: Vec<_> = (0..world.len()).map(|ball| world.center(ball)).collect();
        world.step(&plate(tick as f32 * dt));
        for (ball, &start) in before.iter().enumerate() {
            let [_, y] = world.center(ball);
            assert!(y > Y + 200.0 && y <= Y + 291.01, "{y}");
            // Its own speed, the plate, and a part of its radius to come out of others.
            let longest = (settings.max_speed + 400.0) * dt + 0.5 * settings.ball_radius;
            let way = distance(world.center(ball), start);
            assert!(way <= longest, "{way} px in one step");
        }
    }
}
