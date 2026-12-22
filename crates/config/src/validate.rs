use std::fmt;

use sekans_styles::{Value, turkish};

use crate::field::Rule;
use crate::{BallMultiplierConfig, Field, GameConfig, ProjectConfig, SCHEMA_VERSION, limits};

/// A setting with an unusable value. `Display` gives the Turkish message shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: Field,
    pub message: String,
}

impl FieldError {
    /// The value breaks the rule of the field.
    pub(crate) fn value(field: Field, found: impl fmt::Display) -> Self {
        Self {
            field,
            message: format!(
                "“{}” {}; girilen değer: {found}.",
                field.label(),
                field.rule()
            ),
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FieldError {}

impl ProjectConfig {
    /// Checks every setting and returns all problems, not only the first.
    pub fn validate(&self) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        if self.schema_version != SCHEMA_VERSION {
            errors.push(FieldError::value(Field::SchemaVersion, self.schema_version));
        }
        match &self.mode {
            GameConfig::BallMultiplier(config) => config.check(&mut errors),
        }
        for (field, text) in [
            (Field::AppVersion, &self.app_version),
            (Field::Title, &self.texts.title),
            (Field::Subtitle, &self.texts.subtitle),
            (Field::CounterLabel, &self.texts.counter_label),
            (Field::GoalReached, &self.texts.goal_reached),
            (Field::TimeUp, &self.texts.time_up),
        ] {
            let length = text.chars().count();
            if length > limits::TEXT_MAX_CHARS {
                errors.push(FieldError::value(field, format!("{length} karakter")));
            }
        }
        for (field, value) in [
            (Field::Volume, self.sound.volume),
            (Field::HitVolume, self.sound.hit_volume),
            (Field::MilestoneVolume, self.sound.milestone_volume),
            (Field::FinaleVolume, self.sound.finale_volume),
        ] {
            check_number(field, value, &mut errors);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

impl BallMultiplierConfig {
    fn check(&self, errors: &mut Vec<FieldError>) {
        for (field, value) in [
            (Field::InitialBalls, self.initial_balls),
            (Field::Goal, self.goal),
            (Field::MaxBalls, self.max_balls),
        ] {
            check_count(field, value, errors);
        }
        for (field, value) in [
            (Field::BallRadius, self.ball_radius),
            (Field::Gravity, self.gravity),
            (Field::Bounce, self.bounce),
            (Field::MaxSpeed, self.max_speed),
            (Field::MinImpactSpeed, self.min_impact_speed),
            (Field::BallCooldown, self.ball_cooldown),
            (Field::TimeLimit, self.time_limit),
        ] {
            check_number(field, value, errors);
        }

        let (initial, goal, max) = (self.initial_balls, self.goal, self.max_balls);
        if goal > max {
            errors.push(FieldError {
                field: Field::Goal,
                message: format!(
                    "“Hedef” ({goal}), “En fazla top” değerinden ({max}) büyük olamaz; \
                     yoksa hedefe hiç ulaşılamaz."
                ),
            });
        }
        if initial >= goal {
            errors.push(FieldError {
                field: Field::InitialBalls,
                message: format!(
                    "“Başlangıç topu” ({initial}), “Hedef” değerinden ({goal}) küçük olmalı; \
                     yoksa oyun başlamadan biter."
                ),
            });
        }
        if initial > max {
            errors.push(FieldError {
                field: Field::InitialBalls,
                message: format!(
                    "“Başlangıç topu” ({initial}), “En fazla top” değerinden ({max}) büyük olamaz."
                ),
            });
        }

        let mut arm_errors = Vec::new();
        self.check_arms(&mut arm_errors);
        // A radius outside its range is already reported and says nothing about the rest.
        if limits::BALL_RADIUS.contains(&self.ball_radius) {
            // Neither do unusable arms. Then only what never fits is wrong for sure.
            let capacity = if arm_errors.is_empty() {
                self.ball_capacity()
            } else {
                limits::ball_capacity(self.ball_radius)
            };
            self.check_capacity(capacity, errors);
        }
        errors.append(&mut arm_errors);
    }

    /// Both counts have the same cause and cure, so they share one message.
    fn check_capacity(&self, capacity: u32, errors: &mut Vec<FieldError>) {
        let (goal, max) = (self.goal, self.max_balls);
        let (field, counts, cure) = match (max > capacity, goal > capacity) {
            (false, false) => return,
            (true, false) => (
                Field::MaxBalls,
                format!("“En fazla top” ({max})"),
                "bu sayıyı",
            ),
            (false, true) => (Field::Goal, format!("“Hedef” ({goal})"), "bu sayıyı"),
            (true, true) => (
                Field::MaxBalls,
                format!("“En fazla top” ({max}) ve “Hedef” ({goal})"),
                "bu sayıları",
            ),
        };
        errors.push(FieldError {
            field,
            message: format!(
                "{counts} çembere sığmıyor: “Top yarıçapı” {} px iken en fazla {capacity} top \
                 sığar. Top yarıçapını küçült veya {cure} azalt.",
                turkish(self.ball_radius)
            ),
        });
    }

    /// The style knows what its settings accept.
    fn check_arms(&self, errors: &mut Vec<FieldError>) {
        let is_radius_usable = limits::BALL_RADIUS.contains(&self.ball_radius);
        for (setting, value) in self.arms.iter() {
            let field = Field::ArmSetting(setting);
            let is_used = self.arms.uses(setting, self.ball_radius);
            let value = match value {
                Value::Count(value) if is_used => {
                    check_count(field, value, errors);
                    continue;
                }
                // JSON cannot store NaN and infinity, so they are refused even where nobody reads
                // them.
                Value::Number(value) if is_used || !value.is_finite() => value,
                _ => continue,
            };
            let Rule::Number(range, unit) = field.rule() else {
                continue;
            };
            if !range.contains(&value) {
                errors.push(FieldError::value(field, turkish(value)));
            } else if is_radius_usable
                && let Some(most) = self.arms.most(setting, self.ball_radius)
                && value > most.value
            {
                errors.push(FieldError {
                    field,
                    message: format!(
                        "“{}” ({} {unit}) fazla: {}",
                        setting.name,
                        turkish(value),
                        most.reason
                    ),
                });
            }
        }
    }
}

fn check_count(field: Field, value: u32, errors: &mut Vec<FieldError>) {
    if let Rule::Count(range) = field.rule()
        && !range.contains(&value)
    {
        errors.push(FieldError::value(field, value));
    }
}

/// NaN and infinity are outside every range.
fn check_number(field: Field, value: f32, errors: &mut Vec<FieldError>) {
    if let Rule::Number(range, _) = field.rule()
        && !range.contains(&value)
    {
        errors.push(FieldError::value(field, turkish(value)));
    }
}

#[cfg(test)]
mod tests {
    use sekans_styles::{ArmConfig, BALL_RADIUS, Setting, find};

    use super::*;

    fn ball(config: &mut ProjectConfig) -> &mut BallMultiplierConfig {
        let GameConfig::BallMultiplier(ball) = &mut config.mode;
        ball
    }

    fn arms(style: &str) -> ArmConfig {
        ArmConfig::new(find(style).unwrap(), 9.0)
    }

    fn setting(style: &str, id: &str) -> Field {
        let settings: &'static [Setting] = find(style).unwrap().settings;
        Field::ArmSetting(settings.iter().find(|setting| setting.id == id).unwrap())
    }

    /// Errors after changing the defaults.
    fn errors(change: impl FnOnce(&mut ProjectConfig)) -> Vec<FieldError> {
        let mut config = ProjectConfig::default();
        change(&mut config);
        config.validate().err().unwrap_or_default()
    }

    #[test]
    fn whole_numbers_accept_exactly_their_range() {
        type Slot = fn(&mut BallMultiplierConfig) -> &mut u32;
        // Field, access, default, smallest and largest value of PLAN.md 4.4.
        let table: [(Field, Slot, u32, u32, u32); 3] = [
            (Field::InitialBalls, |b| &mut b.initial_balls, 1, 1, 50),
            (Field::Goal, |b| &mut b.goal, 1000, 10, 33200),
            (Field::MaxBalls, |b| &mut b.max_balls, 1000, 10, 33200),
        ];
        for (field, slot, default, min, max) in table {
            assert_eq!(*slot(ball(&mut ProjectConfig::default())), default);
            let with = |value: u32| {
                errors(|config| {
                    let ball = ball(config);
                    // Keeps the rules between fields out of this test.
                    ball.ball_radius = 2.0;
                    match field {
                        Field::Goal => ball.max_balls = value,
                        Field::MaxBalls => ball.goal = value,
                        _ => {}
                    }
                    *slot(ball) = value;
                })
            };
            assert_eq!(with(min), [], "{field:?}");
            // Only the empty circle would have room for the most balls.
            let largest = with(max);
            let is_about_room = |e: &FieldError| e.message.contains("çembere sığmıyor");
            assert!(largest.iter().all(is_about_room), "{largest:?}");
            for wrong in [min.checked_sub(1), Some(max + 1)].into_iter().flatten() {
                let expected = format!(
                    "“{}” {min} ile {max} arasında bir tam sayı olmalı; girilen değer: {wrong}.",
                    field.label()
                );
                assert!(
                    with(wrong)
                        .iter()
                        .any(|e| e.field == field && e.message == expected),
                    "{expected}"
                );
            }
        }
    }

    #[test]
    fn decimal_numbers_accept_exactly_their_range() {
        type Slot = fn(&mut ProjectConfig) -> &mut f32;
        // Field, access, default, smallest and largest value of PLAN.md 4.4, range in the message.
        #[rustfmt::skip]
        let table: [(Field, Slot, f32, f32, f32, &str); 11] = [
            (Field::BallRadius, |c| &mut ball(c).ball_radius, 10.5, 2.0, 40.0, "2 ile 40 px"),
            (Field::Gravity, |c| &mut ball(c).gravity, 900.0, 0.0, 3000.0, "0 ile 3000 px/s²"),
            (Field::Bounce, |c| &mut ball(c).bounce, 0.9, 0.0, 1.0, "0 ile 1"),
            (Field::MaxSpeed, |c| &mut ball(c).max_speed, 1600.0, 200.0, 2500.0, "200 ile 2500 px/s"),
            (Field::MinImpactSpeed, |c| &mut ball(c).min_impact_speed, 80.0, 0.0, 500.0, "0 ile 500 px/s"),
            (Field::BallCooldown, |c| &mut ball(c).ball_cooldown, 0.25, 0.05, 2.0, "0,05 ile 2 saniye"),
            (Field::TimeLimit, |c| &mut ball(c).time_limit, 45.0, 5.0, 180.0, "5 ile 180 saniye"),
            (Field::Volume, |c| &mut c.sound.volume, 1.0, 0.0, 1.0, "0 ile 1"),
            (Field::HitVolume, |c| &mut c.sound.hit_volume, 1.0, 0.0, 1.0, "0 ile 1"),
            (Field::MilestoneVolume, |c| &mut c.sound.milestone_volume, 1.0, 0.0, 1.0, "0 ile 1"),
            (Field::FinaleVolume, |c| &mut c.sound.finale_volume, 1.0, 0.0, 1.0, "0 ile 1"),
        ];
        for (field, slot, default, min, max, range) in table {
            assert_eq!(*slot(&mut ProjectConfig::default()), default);
            let with = |value: f32| {
                errors(|config| {
                    // Keeps the rules between fields out of this test.
                    let ball = ball(config);
                    (ball.goal, ball.max_balls) = (50, 50);
                    if field == Field::BallRadius {
                        ball.arms.set("length", 300.0);
                    }
                    *slot(config) = value;
                })
            };
            assert_eq!(with(min), [], "{field:?}");
            assert_eq!(with(max), [], "{field:?}");
            for (wrong, shown) in [
                (min.next_down(), turkish(min.next_down())),
                (max.next_up(), turkish(max.next_up())),
                (min - 1.5, turkish(min - 1.5)),
                (f32::NAN, "sayı değil".to_owned()),
                (f32::INFINITY, "sonsuz".to_owned()),
                (f32::NEG_INFINITY, "sonsuz".to_owned()),
            ] {
                let message = format!(
                    "“{}” {range} arasında bir sayı olmalı; girilen değer: {shown}.",
                    field.label()
                );
                assert_eq!(with(wrong), [FieldError { field, message }]);
            }
        }
    }

    #[test]
    fn texts_are_limited_by_characters_not_bytes() {
        type Slot = fn(&mut ProjectConfig) -> &mut String;
        let table: [(Field, Slot); 6] = [
            (Field::AppVersion, |c| &mut c.app_version),
            (Field::Title, |c| &mut c.texts.title),
            (Field::Subtitle, |c| &mut c.texts.subtitle),
            (Field::CounterLabel, |c| &mut c.texts.counter_label),
            (Field::GoalReached, |c| &mut c.texts.goal_reached),
            (Field::TimeUp, |c| &mut c.texts.time_up),
        ];
        for (field, slot) in table {
            let with = |length| errors(|config| *slot(config) = "ğ".repeat(length));
            assert_eq!(with(0), []);
            assert_eq!(with(60), []);
            let message = format!(
                "“{}” en fazla 60 karakterlik bir metin olmalı; girilen değer: 61 karakter.",
                field.label()
            );
            assert_eq!(with(61), [FieldError { field, message }]);
        }
    }

    #[test]
    fn ball_counts_have_to_fit_together() {
        let with = |initial, goal, max| {
            errors(|config| {
                let ball = ball(config);
                (ball.initial_balls, ball.goal, ball.max_balls) = (initial, goal, max);
            })
        };
        assert_eq!(with(1, 1000, 1000), []);
        assert_eq!(with(49, 50, 50), []);

        let unreachable = with(1, 1001, 1000);
        assert_eq!(unreachable.len(), 1);
        assert_eq!(unreachable[0].field, Field::Goal);
        assert!(unreachable[0].message.contains("hiç ulaşılamaz"));

        for goal in [50, 49] {
            let already_over = with(50, goal, 1000);
            assert_eq!(already_over.len(), 1);
            assert_eq!(already_over[0].field, Field::InitialBalls);
            assert!(already_over[0].message.contains("başlamadan biter"));
        }

        let too_many = with(50, 1000, 49);
        assert_eq!(too_many.len(), 2);
        assert_eq!(too_many[1].field, Field::InitialBalls);
        assert!(
            too_many[1]
                .message
                .contains("“En fazla top” değerinden (49)")
        );
    }

    #[test]
    fn the_balls_have_to_fit_into_the_circle() {
        let with = |ball_radius, goal, max| {
            errors(|config| {
                let ball = ball(config);
                (ball.ball_radius, ball.goal, ball.max_balls) = (ball_radius, goal, max);
                ball.arms.set("length", 300.0);
            })
        };
        for (ball_radius, capacity) in [(9.0, 1543), (18.0, 385), (40.0, 78)] {
            assert_eq!(with(ball_radius, capacity, capacity), []);
            assert_eq!(with(ball_radius, capacity, capacity + 1).len(), 1);
        }
        assert_eq!(with(2.0, 30_000, 30_000), []);

        assert_eq!(
            with(12.5, 500, 900),
            [FieldError {
                field: Field::MaxBalls,
                message: "“En fazla top” (900) çembere sığmıyor: “Top yarıçapı” 12,5 px iken en \
                          fazla 800 top sığar. Top yarıçapını küçült veya bu sayıyı azalt."
                    .to_owned(),
            }]
        );
        // One message although both counts are too large.
        assert_eq!(
            with(18.0, 800, 1000),
            [FieldError {
                field: Field::MaxBalls,
                message: "“En fazla top” (1000) ve “Hedef” (800) çembere sığmıyor: “Top yarıçapı” \
                          18 px iken en fazla 385 top sığar. Top yarıçapını küçült veya bu \
                          sayıları azalt."
                    .to_owned(),
            }]
        );
        // Smaller balls alone would not make this goal reachable.
        let goal_only = with(18.0, 450, 200);
        assert_eq!(goal_only.len(), 2);
        assert!(goal_only.iter().all(|error| error.field == Field::Goal));
        assert!(goal_only[0].message.contains("hiç ulaşılamaz"));
        assert!(goal_only[1].message.starts_with("“Hedef” (450) çembere"));
    }

    #[test]
    fn an_unusable_ball_radius_is_the_only_problem_reported() {
        for ball_radius in [0.0, -9.0, 41.0, f32::NAN] {
            let errors = errors(|config| ball(config).ball_radius = ball_radius);
            assert_eq!(errors.len(), 1, "{ball_radius}");
            assert_eq!(errors[0].field, Field::BallRadius);
        }
    }

    #[test]
    fn arm_settings_accept_exactly_their_range() {
        for (style, id, min, max, range) in [
            ("spin", "speed", -5.0, 5.0, "-5 ile 5 rad/s"),
            ("spin", "thickness", 6.0, 40.0, "6 ile 40 px"),
            ("press", "thickness", 6.0, 60.0, "6 ile 60 px"),
            ("scissors", "duration", 1.0, 10.0, "1 ile 10 saniye"),
        ] {
            let field = setting(style, id);
            let with = |value: f32| {
                errors(|config| {
                    let ball = ball(config);
                    ball.arms = arms(style);
                    ball.arms.set(id, value);
                })
            };
            assert_eq!((with(min), with(max)), (vec![], vec![]), "{field:?}");
            for wrong in [min.next_down(), max.next_up(), f32::NAN, f32::INFINITY] {
                let message = format!(
                    "“{}” {range} arasında bir sayı olmalı; girilen değer: {}.",
                    field.label(),
                    turkish(wrong)
                );
                assert_eq!(with(wrong), [FieldError { field, message }]);
            }
        }
        let with = |count: u32| errors(|config| ball(config).arms.set("count", count));
        assert_eq!((with(0), with(12)), (vec![], vec![]));
        assert_eq!(
            with(13)[0].message,
            "“Kol sayısı” 0 ile 12 arasında bir tam sayı olmalı; girilen değer: 13."
        );
    }

    #[test]
    fn balls_have_to_pass_the_tips_of_the_arms() {
        let with = |style, length: f32, ball_radius: f32| {
            errors(|config| {
                let ball = ball(config);
                (ball.goal, ball.max_balls) = (50, 50);
                ball.ball_radius = ball_radius;
                ball.arms = arms(style);
                ball.arms.renew(BALL_RADIUS, ball_radius);
                ball.arms.set("length", length);
            })
        };
        for style in ["spin", "scissors"] {
            for (longest, ball_radius) in [(390.4, 4.0), (378.4, 9.0), (304.0, 40.0)] {
                assert_eq!(with(style, longest, ball_radius), []);
                let errors = with(style, longest.next_up(), ball_radius);
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].field, setting(style, "length"));
            }
            assert_eq!(
                with(style, 380.5, 9.0)[0].message,
                "“Kol uzunluğu” (380,5 px) fazla: kolun ucu ile çember arasından top geçemez, \
                 toplar sıkışır. “Top yarıçapı” 9 px iken en fazla 378 px olabilir. Kolu kısalt \
                 veya top yarıçapını küçült."
            );
            // Outside the range only the range is reported.
            assert_eq!(with(style, 743.0, 9.0).len(), 1);
        }
        // The plate of a press meets the table, where the circle is narrow.
        assert_eq!(with("press", 485.0, 9.0), []);
        let errors = with("press", 487.0, 9.0);
        assert!(errors[0].message.contains("en fazla 485 px"), "{errors:?}");
        assert_eq!(
            with("opposed", 340.0, 9.0)[0].message,
            "“Kol uzunluğu” (340 px) fazla: karşılıklı kollar her buluşmada topların çoğunu arada \
             bırakır, çember boş görünür. En fazla 320 px olabilir. Kolu kısalt."
        );
    }

    #[test]
    fn settings_that_change_nothing_are_ignored() {
        let errors = errors(|config| {
            let arms = &mut ball(config).arms;
            arms.set("count", 0u32);
            arms.set("length", 600.0);
            arms.set("speed", 99.0);
        });
        assert_eq!(errors, []);
        // JSON could not store this one.
        let errors = self::errors(|config| {
            let arms = &mut ball(config).arms;
            arms.set("count", 0u32);
            arms.set("speed", f32::NAN);
        });
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn all_problems_are_reported_together() {
        let fields: Vec<_> = errors(|config| {
            config.schema_version = 1;
            config.texts.title = "a".repeat(61);
            config.sound.volume = 2.0;
            ball(config).gravity = -1.0;
            ball(config).arms.set("count", 13u32);
        })
        .iter()
        .map(|error| error.field)
        .collect();
        assert_eq!(
            fields,
            [
                Field::SchemaVersion,
                Field::Gravity,
                setting("spin", "count"),
                Field::Title,
                Field::Volume
            ]
        );
    }
}
