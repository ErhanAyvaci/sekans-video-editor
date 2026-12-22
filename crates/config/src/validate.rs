use std::fmt;

use crate::field::{Rule, turkish};
use crate::{
    BallMultiplierConfig, BladeMotion, Field, GameConfig, ProjectConfig, SCHEMA_VERSION, limits,
};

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
            (Field::BladeCount, self.blade_count),
        ] {
            if self.uses(field)
                && let Rule::Count(range) = field.rule()
                && !range.contains(&value)
            {
                errors.push(FieldError::value(field, value));
            }
        }
        for (field, value) in [
            (Field::BallRadius, self.ball_radius),
            (Field::Gravity, self.gravity),
            (Field::Bounce, self.bounce),
            (Field::MaxSpeed, self.max_speed),
            (Field::MinImpactSpeed, self.min_impact_speed),
            (Field::BallCooldown, self.ball_cooldown),
            (Field::BladeSpeed, self.blade_speed),
            (Field::BladeLength, self.blade_length),
            (Field::BladeThickness, self.blade_thickness),
            (Field::SqueezeDuration, self.squeeze_duration),
            (Field::TimeLimit, self.time_limit),
        ] {
            // JSON cannot store NaN and infinity, so they are refused even where nobody reads them.
            if self.uses(field) || !value.is_finite() {
                check_number(field, value, errors);
            }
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

        // A radius outside its range is already reported and says nothing about the rest.
        if limits::BALL_RADIUS.contains(&self.ball_radius) {
            self.check_capacity(errors);
            self.check_blade_length(errors);
        }
        self.check_blade_thickness(errors);
    }

    /// Whether the chosen blade motion reads this setting.
    fn uses(&self, field: Field) -> bool {
        match field {
            Field::BladeCount | Field::BladeSpeed => self.blade_motion == BladeMotion::Spin,
            Field::SqueezeDuration => self.blade_motion != BladeMotion::Spin,
            _ => true,
        }
    }

    /// Both counts have the same cause and cure, so they share one message.
    fn check_capacity(&self, errors: &mut Vec<FieldError>) {
        let capacity = self.ball_capacity();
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

    fn check_blade_length(&self, errors: &mut Vec<FieldError>) {
        let no_blades = self.has_no_blades();
        let longest = self.longest_blade();
        if no_blades
            || !limits::BLADE_LENGTH.contains(&self.blade_length)
            || self.blade_length <= longest
        {
            return;
        }
        let length = turkish(self.blade_length);
        // Then smaller balls would not help.
        let sweeps_too_much =
            self.blade_motion == BladeMotion::Opposed && self.blade_length <= self.longest_reach();
        let message = if sweeps_too_much {
            format!(
                "“Kol uzunluğu” ({length} px) fazla: karşılıklı kollar her buluşmada topların \
                 çoğunu arada bırakır, çember boş görünür. En fazla {} px olabilir. Kolu kısalt.",
                longest.floor()
            )
        } else {
            format!(
                "“Kol uzunluğu” ({length} px) fazla: kolun ucu ile çember arasından top geçemez, \
                 toplar sıkışır. “Top yarıçapı” {} px iken en fazla {} px olabilir. Kolu kısalt \
                 veya top yarıçapını küçült.",
                turkish(self.ball_radius),
                longest.floor()
            )
        };
        errors.push(FieldError {
            field: Field::BladeLength,
            message,
        });
    }

    fn check_blade_thickness(&self, errors: &mut Vec<FieldError>) {
        let thickest = self.thickest_blade();
        if self.has_no_blades()
            || !limits::BLADE_THICKNESS.contains(&self.blade_thickness)
            || self.blade_thickness <= thickest
        {
            return;
        }
        errors.push(FieldError {
            field: Field::BladeThickness,
            message: format!(
                "“Kol kalınlığı” ({} px) fazla: yalnızca Pres'te {thickest} px üstüne çıkabilir. \
                 Kolu incelt.",
                turkish(self.blade_thickness)
            ),
        });
    }

    fn has_no_blades(&self) -> bool {
        self.blade_motion == BladeMotion::Spin && self.blade_count == 0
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
    use super::*;
    use crate::PressDirection;

    fn ball(config: &mut ProjectConfig) -> &mut BallMultiplierConfig {
        let GameConfig::BallMultiplier(ball) = &mut config.mode;
        ball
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
        let table: [(Field, Slot, u32, u32, u32); 4] = [
            (Field::InitialBalls, |b| &mut b.initial_balls, 1, 1, 50),
            (Field::Goal, |b| &mut b.goal, 1000, 10, 22000),
            (Field::MaxBalls, |b| &mut b.max_balls, 1000, 10, 22000),
            (Field::BladeCount, |b| &mut b.blade_count, 6, 0, 12),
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
            assert_eq!(with(max), [], "{field:?}");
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
        let table: [(Field, Slot, f32, f32, f32, &str); 15] = [
            (Field::BallRadius, |c| &mut ball(c).ball_radius, 9.0, 2.0, 40.0, "2 ile 40 px"),
            (Field::Gravity, |c| &mut ball(c).gravity, 900.0, 0.0, 3000.0, "0 ile 3000 px/s²"),
            (Field::Bounce, |c| &mut ball(c).bounce, 0.9, 0.0, 1.0, "0 ile 1"),
            (Field::MaxSpeed, |c| &mut ball(c).max_speed, 1600.0, 200.0, 2500.0, "200 ile 2500 px/s"),
            (Field::MinImpactSpeed, |c| &mut ball(c).min_impact_speed, 80.0, 0.0, 500.0, "0 ile 500 px/s"),
            (Field::BallCooldown, |c| &mut ball(c).ball_cooldown, 0.25, 0.05, 2.0, "0,05 ile 2 saniye"),
            (Field::BladeSpeed, |c| &mut ball(c).blade_speed, 0.8, -5.0, 5.0, "-5 ile 5 rad/s"),
            (Field::BladeLength, |c| &mut ball(c).blade_length, 360.0, 60.0, 742.0, "60 ile 742 px"),
            (Field::BladeThickness, |c| &mut ball(c).blade_thickness, 16.0, 6.0, 60.0, "6 ile 60 px"),
            (Field::SqueezeDuration, |c| &mut ball(c).squeeze_duration, 2.0, 1.0, 10.0, "1 ile 10 saniye"),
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
                    match field {
                        // Only the tiniest balls pass the longest blades.
                        Field::BladeLength => {
                            ball.blade_motion = BladeMotion::Press;
                            ball.press_direction = PressDirection::FromSides;
                            ball.ball_radius = 2.0;
                        }
                        Field::SqueezeDuration | Field::BladeThickness => {
                            ball.blade_motion = BladeMotion::Press;
                        }
                        Field::BallRadius => ball.blade_length = 300.0,
                        _ => {}
                    }
                    if ball.blade_motion == BladeMotion::Press && field != Field::BladeLength {
                        ball.blade_length = 400.0;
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
                ball.blade_length = 300.0;
            })
        };
        for (ball_radius, capacity) in [(9.0, 1086), (18.0, 271), (40.0, 55)] {
            assert_eq!(with(ball_radius, capacity, capacity), []);
            assert_eq!(with(ball_radius, capacity, capacity + 1).len(), 1);
        }
        assert_eq!(with(2.0, 22_000, 22_000), []);

        assert_eq!(
            with(12.5, 500, 900),
            [FieldError {
                field: Field::MaxBalls,
                message: "“En fazla top” (900) çembere sığmıyor: “Top yarıçapı” 12,5 px iken en \
                          fazla 563 top sığar. Top yarıçapını küçült veya bu sayıyı azalt."
                    .to_owned(),
            }]
        );
        // One message although both counts are too large.
        assert_eq!(
            with(18.0, 800, 1000),
            [FieldError {
                field: Field::MaxBalls,
                message: "“En fazla top” (1000) ve “Hedef” (800) çembere sığmıyor: “Top yarıçapı” \
                          18 px iken en fazla 271 top sığar. Top yarıçapını küçült veya bu \
                          sayıları azalt."
                    .to_owned(),
            }]
        );
        // Smaller balls alone would not make this goal reachable.
        let goal_only = with(18.0, 300, 200);
        assert_eq!(goal_only.len(), 2);
        assert!(goal_only.iter().all(|error| error.field == Field::Goal));
        assert!(goal_only[0].message.contains("hiç ulaşılamaz"));
        assert!(goal_only[1].message.starts_with("“Hedef” (300) çembere"));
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
    fn balls_have_to_pass_the_tips_of_the_blades() {
        let with = |motion, blade_length, ball_radius: f32| {
            errors(|config| {
                let ball = ball(config);
                (ball.goal, ball.max_balls) = (50, 50);
                ball.blade_motion = motion;
                ball.blade_length = blade_length;
                ball.ball_radius = ball_radius;
            })
        };
        for motion in [BladeMotion::Spin, BladeMotion::Scissors] {
            for (longest, ball_radius) in [(390.4, 4.0), (378.4, 9.0), (304.0, 40.0)] {
                assert_eq!(with(motion, longest, ball_radius), []);
                let errors = with(motion, longest.next_up(), ball_radius);
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].field, Field::BladeLength);
            }
            assert_eq!(
                with(motion, 380.5, 9.0)[0].message,
                "“Kol uzunluğu” (380,5 px) fazla: kolun ucu ile çember arasından top geçemez, \
                 toplar sıkışır. “Top yarıçapı” 9 px iken en fazla 378 px olabilir. Kolu kısalt \
                 veya top yarıçapını küçült."
            );
            // Outside the range only the range is reported.
            assert_eq!(with(motion, 743.0, 9.0).len(), 1);
        }
        // The plate of a press meets the table, where the circle is narrow.
        assert_eq!(with(BladeMotion::Press, 485.0, 9.0), []);
        let errors = with(BladeMotion::Press, 487.0, 9.0);
        assert!(errors[0].message.contains("en fazla 485 px"), "{errors:?}");
    }

    #[test]
    fn long_opposed_blades_are_refused_for_their_own_reason() {
        let with = |blade_length| {
            errors(|config| {
                ball(config).blade_motion = BladeMotion::Opposed;
                ball(config).blade_length = blade_length;
            })
        };
        assert_eq!(with(320.0), []);
        assert_eq!(
            with(340.0),
            [FieldError {
                field: Field::BladeLength,
                message: "“Kol uzunluğu” (340 px) fazla: karşılıklı kollar her buluşmada topların \
                          çoğunu arada bırakır, çember boş görünür. En fazla 320 px olabilir. \
                          Kolu kısalt."
                    .to_owned(),
            }]
        );
        // Smaller balls matter as well where not even the tip has room.
        assert!(with(390.0)[0].message.contains("top yarıçapını küçült"));
    }

    #[test]
    fn only_a_press_may_have_thick_blades() {
        let with = |motion, blade_thickness| {
            errors(|config| {
                let ball = ball(config);
                (ball.blade_motion, ball.blade_thickness) = (motion, blade_thickness);
                ball.blade_length = 300.0;
            })
        };
        for motion in BladeMotion::ALL {
            assert_eq!(with(motion, 40.0), []);
        }
        assert_eq!(with(BladeMotion::Press, 60.0), []);
        assert_eq!(
            with(BladeMotion::Spin, 44.5),
            [FieldError {
                field: Field::BladeThickness,
                message: "“Kol kalınlığı” (44,5 px) fazla: yalnızca Pres'te 40 px üstüne \
                          çıkabilir. Kolu incelt."
                    .to_owned(),
            }]
        );
    }

    #[test]
    fn without_blades_their_length_does_not_matter() {
        let errors = errors(|config| {
            ball(config).blade_count = 0;
            ball(config).blade_length = 600.0;
        });
        assert_eq!(errors, []);
    }

    #[test]
    fn settings_of_another_blade_motion_are_ignored() {
        let with = |motion, count, speed, duration| -> Vec<_> {
            errors(|config| {
                let ball = ball(config);
                ball.blade_motion = motion;
                (ball.blade_count, ball.blade_speed) = (count, speed);
                ball.blade_length = 300.0;
                ball.squeeze_duration = duration;
            })
            .iter()
            .map(|error| error.field)
            .collect()
        };
        let all_wrong = |motion| with(motion, 13, 9.0, 0.0);
        assert_eq!(
            all_wrong(BladeMotion::Spin),
            [Field::BladeCount, Field::BladeSpeed]
        );
        for motion in [
            BladeMotion::Opposed,
            BladeMotion::Scissors,
            BladeMotion::Press,
        ] {
            assert_eq!(all_wrong(motion), [Field::SqueezeDuration]);
            assert_eq!(with(motion, 13, 9.0, 2.0), []);
            assert_eq!(with(motion, 6, f32::NAN, 2.0), [Field::BladeSpeed]);
        }
        assert_eq!(
            with(BladeMotion::Spin, 6, 0.8, f32::INFINITY),
            [Field::SqueezeDuration]
        );
    }

    #[test]
    fn all_problems_are_reported_together() {
        let fields: Vec<_> = errors(|config| {
            config.schema_version = 2;
            config.texts.title = "a".repeat(61);
            config.sound.volume = 2.0;
            ball(config).gravity = -1.0;
            ball(config).blade_count = 13;
        })
        .iter()
        .map(|error| error.field)
        .collect();
        assert_eq!(
            fields,
            [
                Field::SchemaVersion,
                Field::BladeCount,
                Field::Gravity,
                Field::Title,
                Field::Volume
            ]
        );
    }
}
