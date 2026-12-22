//! Slider ends that depend on other settings, and one-click repairs for settings that do not fit
//! together.

use sekans_config::{
    BallMultiplierConfig, Field, limits,
    styles::{self, Value},
};

use crate::panel::unit::Unit;

/// Most balls the user can ask for with this ball size and these arms.
pub fn most_balls(ball: &BallMultiplierConfig) -> u32 {
    let most = *limits::MAX_BALLS.end();
    // An unusable size is a problem of its own and says nothing about the number.
    if limits::BALL_RADIUS.contains(&ball.ball_radius) {
        most.min(ball.ball_capacity())
    } else {
        most
    }
}

/// Whether the ball counts are too large for the ball size.
pub fn is_too_full(ball: &BallMultiplierConfig) -> bool {
    ball.goal.max(ball.max_balls) > most_balls(ball)
}

/// Changes the size of the balls, and what the style of the arms makes depend on it.
pub fn resize(ball: &mut BallMultiplierConfig, radius: f32) {
    ball.ball_radius = radius;
    ball.arms.renew(styles::BALL_RADIUS, radius);
}

/// A change that solves one problem.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    /// The setting next to which the fix is offered.
    pub field: Field,
    pub label: String,
    pub result: BallMultiplierConfig,
}

/// Offers for the problems between settings. Values are only changed when the user picks one.
pub fn fixes(ball: &BallMultiplierConfig) -> Vec<Fix> {
    let mut fixes = Vec::new();
    let mut offer = |field, label, change: &dyn Fn(&mut BallMultiplierConfig)| {
        let mut result = ball.clone();
        change(&mut result);
        fixes.push(Fix {
            field,
            label,
            result,
        });
    };
    let most = most_balls(ball);

    if is_too_full(ball) {
        offer(
            Field::BallRadius,
            format!("Top sayısını {most} yap"),
            &|ball| {
                ball.goal = ball.goal.min(most);
                ball.max_balls = ball.max_balls.min(most);
            },
        );
        if let Some(radius) = largest_radius(ball) {
            let shown = Unit::of(Field::BallRadius).format(f64::from(radius));
            offer(
                Field::BallRadius,
                format!("Topu küçült: {shown}"),
                &|ball| resize(ball, radius),
            );
        }
    }
    if ball.goal > ball.max_balls {
        offer(
            Field::Goal,
            format!("Hedefi {} yap", ball.max_balls),
            &|ball| ball.goal = ball.max_balls,
        );
        if ball.goal <= most {
            offer(
                Field::Goal,
                format!("En fazla topu {} yap", ball.goal),
                &|ball| ball.max_balls = ball.goal,
            );
        }
    }
    let initial = ball.goal.min(ball.max_balls).saturating_sub(1);
    if ball.initial_balls > initial && limits::INITIAL_BALLS.contains(&initial) {
        offer(
            Field::InitialBalls,
            format!("Başlangıcı {initial} yap"),
            &|ball| ball.initial_balls = initial,
        );
    }
    for (setting, value) in ball.arms.iter() {
        if let Value::Number(value) = value
            && ball.arms.uses(setting, ball.ball_radius)
            && let Some(most) = ball.arms.most(setting, ball.ball_radius)
            && value > most.value
        {
            let field = Field::ArmSetting(setting);
            let unit = Unit::of(field);
            let most = unit.round_down(f64::from(most.value));
            offer(
                field,
                format!("{} yap", unit.format(unit.show(most))),
                &|ball| ball.arms.change(setting.id, most as f32, ball.ball_radius),
            );
        }
    }
    fixes
}

/// Ways to a burst at the end for settings that have none. The settings are fine without it, so
/// this is no problem that [`fixes`] would solve.
pub fn ways_to_burst(ball: &BallMultiplierConfig) -> Vec<Fix> {
    let mut ways = Vec::new();
    if ball.bursts_at_goal() {
        return ways;
    }
    let mut more = ball.clone();
    more.goal = ball.full_from();
    more.max_balls = ball.max_balls.max(more.goal);
    ways.push(Fix {
        field: Field::BurstCondition,
        label: format!("Hedefi {} yap", more.goal),
        result: more,
    });
    if let Some(bigger) = grown_until_full(ball) {
        let shown = Unit::of(Field::BallRadius).format(f64::from(bigger.ball_radius));
        ways.push(Fix {
            field: Field::BurstCondition,
            label: format!("Topu büyüt: {shown}"),
            result: bigger,
        });
    }
    ways
}

/// With the smallest balls, in tenths of a pixel, of which the goal fills the circle.
fn grown_until_full(ball: &BallMultiplierConfig) -> Option<BallMultiplierConfig> {
    let mut ball = ball.clone();
    let first = (ball.ball_radius * 10.0).floor() as u32 + 1;
    let last = (*limits::BALL_RADIUS.end() * 10.0).round() as u32;
    let radius = (first..=last)
        .map(|tenths| tenths as f32 / 10.0)
        .find(|radius| {
            resize(&mut ball, *radius);
            ball.bursts_at_goal()
        })?;
    resize(&mut ball, radius);
    ball.max_balls = ball.max_balls.min(most_balls(&ball));
    // One size may have too much room and the next one too little.
    (ball.goal <= ball.max_balls).then_some(ball)
}

/// Largest ball size, in tenths of a pixel, at which all balls fit.
fn largest_radius(ball: &BallMultiplierConfig) -> Option<f32> {
    let mut ball = ball.clone();
    let tenths = |radius: f32| (radius * 10.0).round() as u32;
    (tenths(*limits::BALL_RADIUS.start())..=tenths(*limits::BALL_RADIUS.end()))
        .rev()
        .map(|radius| radius as f32 / 10.0)
        .find(|radius| {
            resize(&mut ball, *radius);
            !is_too_full(&ball)
        })
}

#[cfg(test)]
mod tests {
    use sekans_config::{ArmConfig, BurstCondition, ProjectConfig, styles::Style};

    use super::*;
    use crate::settings::{ball_mut, random::Rng};

    fn errors(ball: &BallMultiplierConfig) -> usize {
        let mut config = ProjectConfig::default();
        *ball_mut(&mut config) = ball.clone();
        config.validate().err().map_or(0, |errors| errors.len())
    }

    /// The default game with balls that are too big for it.
    fn big_balls(style: &'static Style) -> BallMultiplierConfig {
        BallMultiplierConfig {
            ball_radius: 18.0,
            arms: ArmConfig::new(style, 18.0),
            ..Default::default()
        }
    }

    #[test]
    fn the_solid_parts_of_a_style_count() {
        for style in styles::ALL {
            let mut ball = big_balls(style);
            assert_eq!(most_balls(&ball), ball.ball_capacity(), "{style:?}");
            ball.ball_radius = *limits::BALL_RADIUS.start();
            assert!(most_balls(&ball) > 10_000, "{style:?}");
            ball.ball_radius = f32::NAN;
            assert_eq!(most_balls(&ball), *limits::MAX_BALLS.end());
        }
    }

    #[test]
    fn a_ball_that_grew_too_big_gets_two_offers() {
        for style in styles::ALL {
            let ball = big_balls(style);
            let most = ball.ball_capacity();
            assert!(is_too_full(&ball));
            let fixes = fixes(&ball);
            assert_eq!(fixes.len(), 2, "{fixes:?}");
            assert_eq!(fixes[0].label, format!("Top sayısını {most} yap"));
            assert!(fixes[1].label.starts_with("Topu küçült: "));
            for fix in &fixes {
                assert_eq!(fix.field, Field::BallRadius);
                assert_eq!(errors(&fix.result), 0, "{}", fix.label);
            }
            let fewer = &fixes[0].result;
            assert_eq!((fewer.goal, fewer.max_balls), (most, most));
            assert_eq!(fewer.ball_radius, 18.0);
            let mut smaller = fixes[1].result.clone();
            assert_eq!(smaller.goal, ball.goal);
            // The arms follow, and nothing larger would do.
            assert_eq!(smaller.arms, ArmConfig::new(style, smaller.ball_radius));
            let next = ((smaller.ball_radius * 10.0).round() + 1.0) / 10.0;
            resize(&mut smaller, next);
            assert!(is_too_full(&smaller));
        }
    }

    #[test]
    fn a_setting_beyond_its_end_is_shortened() {
        let mut ball = BallMultiplierConfig::default();
        resize(&mut ball, 9.0);
        ball.arms.set("length", 400.0);
        let fix = fixes(&ball).remove(0);
        assert_eq!(fix.label, "378 px yap");
        assert_eq!(fix.result.arms.number("length"), 378.0);
        assert_eq!(errors(&fix.result), 0);
    }

    #[test]
    fn a_calm_finale_can_be_turned_into_a_burst() {
        for style in styles::ALL {
            for (radius, goal, max_balls) in [(10.5, 500, 1000), (4.0, 300, 300), (9.0, 100, 900)] {
                let mut ball = BallMultiplierConfig {
                    goal,
                    max_balls,
                    ..Default::default()
                };
                ball.arms.change_style(style, radius);
                resize(&mut ball, radius);
                assert!(!ball.bursts_at_goal() && errors(&ball) == 0, "{ball:?}");
                let ways = ways_to_burst(&ball);
                assert_eq!(ways.len(), 2, "{ways:?}");
                for way in &ways {
                    assert!(way.result.bursts_at_goal(), "{way:?}");
                    assert_eq!(errors(&way.result), 0, "{way:?}");
                    assert_eq!(ways_to_burst(&way.result), []);
                }
                let (more, bigger) = (&ways[0].result, &ways[1].result);
                assert_eq!((more.goal, more.ball_radius), (ball.full_from(), radius));
                assert_eq!(ways[0].label, format!("Hedefi {} yap", more.goal));
                assert_eq!(bigger.goal, goal);
                assert!(bigger.ball_radius > radius);
                // Nothing smaller would do.
                let mut smaller = bigger.clone();
                resize(&mut smaller, bigger.ball_radius - 0.1);
                assert!(!smaller.bursts_at_goal(), "{smaller:?}");
            }
        }
    }

    #[test]
    fn so_few_balls_never_fill_the_circle() {
        let mut ball = BallMultiplierConfig {
            goal: 10,
            max_balls: 10,
            ..Default::default()
        };
        let ways = ways_to_burst(&ball);
        assert_eq!(ways.len(), 1, "no ball is large enough: {ways:?}");
        assert_eq!(errors(&ways[0].result), 0);
        ball.burst_condition = BurstCondition::GoalReached;
        assert_eq!(ways_to_burst(&ball), []);
    }

    #[test]
    fn valid_settings_need_no_fix() {
        assert_eq!(fixes(&BallMultiplierConfig::default()), []);
        assert!(!is_too_full(&BallMultiplierConfig::default()));
    }

    #[test]
    fn whatever_the_sliders_allow_can_be_repaired_by_clicking() {
        let mut rng = Rng::new(7);
        let mut broken = 0;
        for _ in 0..5000 {
            let mut ball = BallMultiplierConfig {
                initial_balls: rng.step(1, 50, 1),
                goal: rng.step(10, 5000, 1),
                max_balls: rng.step(10, *limits::MAX_BALLS.end(), 1),
                ball_radius: rng.step(20, 400, 1) as f32 / 10.0,
                arms: ArmConfig::new(rng.pick(styles::ALL), 9.0),
                ..Default::default()
            };
            ball.arms.set("length", rng.step(60, 400, 1) as f32);
            // Small counts are where the starting balls get in the way.
            if rng.step(0, 1, 1) == 0 {
                ball.goal = rng.step(10, 60, 1);
                ball.max_balls = rng.step(10, 60, 1);
            }
            broken += usize::from(errors(&ball) > 0);
            for _ in 0..6 {
                let mut offers = fixes(&ball);
                assert_eq!(offers.is_empty(), errors(&ball) == 0, "{ball:?}");
                if offers.is_empty() {
                    break;
                }
                let choice = rng.step(0, offers.len() as u32 - 1, 1) as usize;
                ball = offers.swap_remove(choice).result;
            }
            assert_eq!(errors(&ball), 0, "{ball:?}");
        }
        assert!(broken > 1000);
    }
}
