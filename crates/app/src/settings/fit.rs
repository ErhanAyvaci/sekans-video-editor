//! Slider ends that depend on other settings, and one-click repairs for settings that do not fit
//! together.

use sekans_config::{BallMultiplierConfig, Field, limits, styles::Value};

/// Most balls the user can ask for at this ball size.
pub fn most_balls(ball_radius: f32) -> u32 {
    limits::ball_capacity(ball_radius).min(*limits::MAX_BALLS.end())
}

/// Whether the ball counts are too large for the ball size.
pub fn is_too_full(ball: &BallMultiplierConfig) -> bool {
    limits::BALL_RADIUS.contains(&ball.ball_radius)
        && ball.goal.max(ball.max_balls) > most_balls(ball.ball_radius)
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
    let most = most_balls(ball.ball_radius);

    if is_too_full(ball) {
        offer(
            Field::BallRadius,
            format!("Top sayısını {most} yap"),
            &|ball| {
                ball.goal = ball.goal.min(most);
                ball.max_balls = ball.max_balls.min(most);
            },
        );
        if let Some(radius) = largest_radius(ball.goal.max(ball.max_balls)) {
            let shown = radius.to_string().replace('.', ",");
            offer(
                Field::BallRadius,
                format!("Topu küçült: {shown} px"),
                &|ball| ball.ball_radius = radius,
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
            let most = most.value.floor();
            offer(
                Field::ArmSetting(setting),
                format!("Kolu {most} px yap"),
                &|ball| ball.arms.set(setting.id, most),
            );
        }
    }
    fixes
}

/// Largest ball size, in tenths of a pixel, at which this many balls fit.
fn largest_radius(balls: u32) -> Option<f32> {
    let tenths = |radius: f32| (radius * 10.0).round() as u32;
    (tenths(*limits::BALL_RADIUS.start())..=tenths(*limits::BALL_RADIUS.end()))
        .rev()
        .map(|radius| radius as f32 / 10.0)
        .find(|radius| most_balls(*radius) >= balls)
}

#[cfg(test)]
mod tests {
    use sekans_config::{ArmConfig, ProjectConfig, styles};

    use super::*;
    use crate::settings::{ball_mut, random::Rng};

    fn errors(ball: &BallMultiplierConfig) -> usize {
        let mut config = ProjectConfig::default();
        *ball_mut(&mut config) = ball.clone();
        config.validate().err().map_or(0, |errors| errors.len())
    }

    #[test]
    fn capacity_limits_the_ball_count() {
        assert_eq!(most_balls(9.0), 1086);
        assert_eq!(most_balls(18.0), 271);
        // More would fit, but the setting ends earlier.
        assert_eq!(most_balls(4.0), 5000);
    }

    #[test]
    fn a_ball_that_grew_too_big_gets_two_offers() {
        let ball = BallMultiplierConfig {
            ball_radius: 18.0,
            ..Default::default()
        };
        assert!(is_too_full(&ball));
        let fixes = fixes(&ball);
        let labels: Vec<_> = fixes.iter().map(|fix| fix.label.as_str()).collect();
        assert_eq!(labels, ["Top sayısını 271 yap", "Topu küçült: 9,3 px"]);
        for fix in &fixes {
            assert_eq!(fix.field, Field::BallRadius);
            assert_eq!(errors(&fix.result), 0, "{}", fix.label);
        }
        assert_eq!(
            (fixes[0].result.goal, fixes[0].result.max_balls),
            (271, 271)
        );
        assert_eq!(fixes[0].result.ball_radius, 18.0);
        assert_eq!(fixes[1].result.goal, 1000);
        assert!(most_balls(9.4) < 1000);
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
                max_balls: rng.step(10, 5000, 1),
                ball_radius: rng.step(40, 400, 1) as f32 / 10.0,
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
