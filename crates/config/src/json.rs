use std::fmt;

use serde_json::Value;

use crate::field::Rule;
use crate::{Field, FieldError, ProjectConfig, SCHEMA_VERSION};

/// The JSON text could not be turned into a usable config, or the config cannot be saved.
///
/// `Display` gives the Turkish message shown to the user. [`detail`](Self::detail) gives the raw
/// text of the JSON reader, which belongs in a log or behind a "details" button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// Not JSON at all, or cut off.
    Malformed {
        line: usize,
        column: usize,
        detail: String,
    },
    /// Valid JSON, but not an object.
    NotAnObject,
    MissingSchemaVersion,
    /// Written by a newer application.
    NewerSchema {
        found: u64,
    },
    /// A key that does not exist, most likely a typing mistake.
    UnknownField {
        path: String,
        detail: String,
    },
    /// The same key is written twice.
    DuplicateField {
        line: usize,
        column: usize,
        detail: String,
    },
    /// A value of the wrong type, or a choice that does not exist.
    WrongType {
        error: FieldError,
        detail: String,
    },
    /// Readable, but [`ProjectConfig::validate`] found these problems.
    Invalid(Vec<FieldError>),
}

impl ConfigError {
    /// Raw technical text behind the message, if there is any.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Malformed { detail, .. }
            | Self::UnknownField { detail, .. }
            | Self::DuplicateField { detail, .. }
            | Self::WrongType { detail, .. } => Some(detail),
            _ => None,
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { line, column, .. } => write!(
                f,
                "Ayar metni bozuk veya yarım kalmış (satır {line}, sütun {column})."
            ),
            Self::NotAnObject => {
                f.write_str("Bu metin Sekans ayarı değil: süslü parantezle başlamalı.")
            }
            Self::MissingSchemaVersion => {
                f.write_str("Ayarlarda “schema_version” yok; Sekans ayarı olmayabilir.")
            }
            Self::NewerSchema { found } => write!(
                f,
                "Bu ayarlar Sekans'ın daha yeni bir sürümüyle kaydedilmiş (ayar biçimi {found}, \
                 desteklenen {SCHEMA_VERSION}). Uygulamayı güncelle."
            ),
            Self::UnknownField { path, .. } => write!(
                f,
                "“{}” adında bir ayar yok. Yazımını kontrol et.",
                shorten(path)
            ),
            Self::DuplicateField { line, column, .. } => write!(
                f,
                "Aynı ayar iki kez yazılmış (ikincisi satır {line}, sütun {column}). Birini sil."
            ),
            Self::WrongType { error, .. } => error.fmt(f),
            Self::Invalid(errors) => {
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        f.write_str("\n")?;
                    }
                    error.fmt(f)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl ProjectConfig {
    /// Reads and validates a config. Settings missing from the text keep their defaults, except
    /// `schema_version`, which is required.
    pub fn from_json(text: &str) -> Result<Self, ConfigError> {
        let json: Value = serde_json::from_str(text).map_err(|error| ConfigError::Malformed {
            line: error.line(),
            column: error.column(),
            detail: error.to_string(),
        })?;
        check_schema_version(&json)?;
        check_groups(&json)?;

        // Reads the text again instead of `json`, which has lost duplicate keys and positions.
        let mut reader = serde_json::Deserializer::from_str(text);
        let config: Self = serde_path_to_error::deserialize(&mut reader)
            .map_err(|error| explain(&error.path().to_string(), error.inner(), &json))?;
        config.validate().map_err(ConfigError::Invalid)?;
        Ok(config)
    }

    /// Writes the config as readable JSON. Fails only for a config that
    /// [`from_json`](Self::from_json) would refuse.
    pub fn to_json(&self) -> Result<String, ConfigError> {
        self.validate().map_err(ConfigError::Invalid)?;
        Ok(serde_json::to_string_pretty(self).expect("plain fields always fit into JSON"))
    }
}

/// Comes first, because a newer layout may differ in every other way.
fn check_schema_version(json: &Value) -> Result<(), ConfigError> {
    let object = json.as_object().ok_or(ConfigError::NotAnObject)?;
    let version = object
        .get("schema_version")
        .ok_or(ConfigError::MissingSchemaVersion)?;
    match version.as_u64() {
        Some(found) if found > u64::from(SCHEMA_VERSION) => Err(ConfigError::NewerSchema { found }),
        Some(_) => Ok(()),
        None => Err(wrong_type(
            Field::SchemaVersion,
            version,
            "expected an unsigned integer",
        )),
    }
}

/// Without this check serde would also accept an array with the values in order.
fn check_groups(json: &Value) -> Result<(), ConfigError> {
    for field in Field::ALL {
        if let Rule::Group = field.rule()
            && let Some(value) = lookup(json, field)
            && !value.is_object()
        {
            return Err(wrong_type(field, value, "expected a JSON object"));
        }
    }
    Ok(())
}

/// Turns an error of the JSON reader at `path` into one that names the setting.
fn explain(path: &str, error: &serde_json::Error, json: &Value) -> ConfigError {
    let detail = error.to_string();
    // The path of this error is only the surrounding object.
    if detail.starts_with("duplicate field") {
        return ConfigError::DuplicateField {
            line: error.line(),
            column: error.column(),
            detail,
        };
    }
    // For a choice written in the wrong form the path can point below the setting.
    let mut place = path;
    loop {
        let known = Field::ALL.into_iter().find(|field| field.path() == place);
        if let Some(field) = known
            && let Some(value) = lookup(json, field)
        {
            if place != path && matches!(field.rule(), Rule::Group) {
                break;
            }
            return wrong_type(field, value, detail);
        }
        match place.rsplit_once('.') {
            Some((parent, _)) => place = parent,
            None => break,
        }
    }
    ConfigError::UnknownField {
        path: path.to_owned(),
        detail,
    }
}

fn lookup(json: &Value, field: Field) -> Option<&Value> {
    json.pointer(&format!("/{}", field.path().replace('.', "/")))
}

fn wrong_type(field: Field, found: &Value, detail: impl Into<String>) -> ConfigError {
    ConfigError::WrongType {
        error: FieldError::value(field, shorten(&found.to_string())),
        detail: detail.into(),
    }
}

/// Keeps pasted content from flooding the message.
fn shorten(text: &str) -> String {
    const MAX_CHARS: usize = 40;
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BallMultiplierConfig, BladeMotion, BurstCondition, GameConfig, Look, PressDirection,
        SoundConfig, SpawnRule, SqueezeEffect, TextConfig, Timbre, limits,
    };

    fn error(text: &str) -> ConfigError {
        ProjectConfig::from_json(text).expect_err(text)
    }

    /// Error for a setting inside "Top Katlama".
    fn ball_error(setting: &str) -> ConfigError {
        error(&format!(
            r#"{{"schema_version": 1, "mode": {{"ball_multiplier": {{{setting}}}}}}}"#
        ))
    }

    fn assert_wrong_type(error: &ConfigError, field: Field, message: &str) {
        assert!(
            matches!(error, ConfigError::WrongType { error, .. } if error.field == field),
            "{error:?}"
        );
        assert_eq!(error.to_string(), message);
        assert!(error.detail().is_some());
    }

    fn round_trip(config: &ProjectConfig) {
        let json = config.to_json().unwrap();
        assert_eq!(ProjectConfig::from_json(&json).as_ref(), Ok(config));
    }

    #[test]
    fn configs_survive_the_round_trip() {
        round_trip(&ProjectConfig::default());

        let changed = ProjectConfig {
            schema_version: SCHEMA_VERSION,
            app_version: "0.0.1-eski".to_owned(),
            seed: u64::MAX,
            mode: GameConfig::BallMultiplier(BallMultiplierConfig {
                initial_balls: 3,
                goal: 2500,
                burst_condition: BurstCondition::GoalReached,
                max_balls: 4000,
                spawn_rule: SpawnRule::DoubleTotal,
                ball_radius: 4.3,
                gravity: 1234.567,
                bounce: 1.0 / 3.0,
                max_speed: 2000.1,
                min_impact_speed: 0.1,
                ball_cooldown: 0.07,
                blade_motion: BladeMotion::Scissors,
                press_direction: PressDirection::FromSides,
                blade_count: 0,
                blade_speed: -2.7,
                blade_length: 123.4,
                blade_thickness: 33.3,
                squeeze_duration: 3.3,
                squeeze_effect: SqueezeEffect::Swell,
                time_limit: 61.7,
            }),
            look: Look::Normal,
            texts: TextConfig {
                title: "ğüşıöç İĞÜŞÖÇ \"tırnak\" \\ 🎱".to_owned(),
                subtitle: String::new(),
                counter_label: "Bilyeler".to_owned(),
                goal_reached: "Oldu: {sayı}".to_owned(),
                time_up: "Olmadı".to_owned(),
            },
            sound: SoundConfig {
                timbre: Timbre::Kalimba,
                volume: 0.35,
                hit_volume: 0.25,
                milestone_volume: 0.5,
                finale_volume: 0.75,
            },
        };
        // Proves that no setting was left at its default.
        let default = serde_json::to_value(ProjectConfig::default()).unwrap();
        let json = serde_json::to_value(&changed).unwrap();
        for field in Field::ALL {
            if field != Field::SchemaVersion {
                assert_ne!(lookup(&json, field), lookup(&default, field), "{field:?}");
            }
        }
        round_trip(&changed);
    }

    #[test]
    fn every_choice_survives_the_round_trip() {
        for timbre in Timbre::ALL {
            let mut config = ProjectConfig::default();
            config.sound.timbre = timbre;
            round_trip(&config);
        }
        for look in Look::ALL {
            round_trip(&ProjectConfig {
                look,
                ..Default::default()
            });
        }
        let round_trip_game = |change: &dyn Fn(&mut BallMultiplierConfig)| {
            let mut game = BallMultiplierConfig {
                blade_length: 300.0,
                ..Default::default()
            };
            change(&mut game);
            round_trip(&ProjectConfig {
                mode: GameConfig::BallMultiplier(game),
                ..Default::default()
            });
        };
        for blade_motion in BladeMotion::ALL {
            round_trip_game(&|game| game.blade_motion = blade_motion);
        }
        for direction in PressDirection::ALL {
            round_trip_game(&|game| game.press_direction = direction);
        }
        for effect in SqueezeEffect::ALL {
            round_trip_game(&|game| game.squeeze_effect = effect);
        }
        for condition in BurstCondition::ALL {
            round_trip_game(&|game| game.burst_condition = condition);
        }
        for spawn_rule in SpawnRule::ALL {
            round_trip_game(&|game| game.spawn_rule = spawn_rule);
        }
    }

    #[test]
    fn decimal_numbers_come_back_bit_for_bit() {
        let mut config = ProjectConfig::default();
        let mut volume = *limits::VOLUME.end();
        for _ in 0..2000 {
            volume = volume.next_down() * 0.991;
            config.sound.volume = volume;
            round_trip(&config);
        }
    }

    #[test]
    fn missing_settings_get_their_defaults() {
        let config = ProjectConfig::from_json(r#"{"schema_version": 1}"#);
        assert_eq!(config, Ok(ProjectConfig::default()));
        let config = config.unwrap();
        assert_eq!(config.look, Look::Neon);
        let GameConfig::BallMultiplier(ball) = config.mode;
        assert_eq!(ball.blade_motion, BladeMotion::Spin);
        assert_eq!((ball.blade_length, ball.squeeze_duration), (360.0, 2.0));
        assert_eq!(ball.squeeze_effect, SqueezeEffect::Squash);
        assert_eq!(ball.press_direction, PressDirection::FromTop);
        assert_eq!(ball.burst_condition, BurstCondition::CircleFull);

        let config = ProjectConfig::from_json(
            r#"{"schema_version": 1, "mode": {"ball_multiplier": {"goal": 500}}, "texts": {}}"#,
        );
        let expected = ProjectConfig {
            mode: GameConfig::BallMultiplier(BallMultiplierConfig {
                goal: 500,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(config, Ok(expected));
    }

    #[test]
    fn a_config_of_the_version_before_opens() {
        // Everything that the first version wrote, with the numbers that a user chose.
        let old = r#"{
            "schema_version": 1, "app_version": "0.1.0", "seed": 7,
            "mode": {"ball_multiplier": {
                "initial_balls": 2, "goal": 900, "max_balls": 1000, "spawn_rule": "plus_two",
                "ball_radius": 9.0, "gravity": 900.0, "bounce": 0.9, "max_speed": 1600.0,
                "min_impact_speed": 80.0, "ball_cooldown": 0.25, "blade_motion": "scissors",
                "blade_count": 6, "blade_speed": 0.8, "blade_length": 280.0,
                "blade_thickness": 16.0, "squeeze_duration": 3.0, "time_limit": 45.0
            }},
            "look": "neon",
            "texts": {"title": "a", "subtitle": "b", "counter_label": "c", "goal_reached": "d",
                "time_up": "e"},
            "sound": {"timbre": "glass", "volume": 0.4}
        }"#;
        let config = ProjectConfig::from_json(old).unwrap();
        let expected = SoundConfig {
            timbre: Timbre::Glass,
            volume: 0.4,
            hit_volume: 1.0,
            milestone_volume: 1.0,
            finale_volume: 1.0,
        };
        assert_eq!(config.sound, expected);
        let GameConfig::BallMultiplier(game) = config.mode;
        assert_eq!((game.goal, game.blade_length), (900, 280.0));
        assert_eq!(game.burst_condition, BurstCondition::CircleFull);
        assert_eq!(game.squeeze_effect, SqueezeEffect::Squash);
    }

    #[test]
    fn broken_json_is_located() {
        let full = ProjectConfig::default().to_json().unwrap();
        let cut_off = &full[..full.find("goal").unwrap()];
        let deep = "[".repeat(100_000);
        for text in [
            "",
            "merhaba",
            "{",
            cut_off,
            r#"{"schema_version": NaN}"#,
            &deep,
        ] {
            let error = error(text);
            assert!(matches!(error, ConfigError::Malformed { .. }), "{error:?}");
        }
        let error = error("{\n  \"schema_version\": 1,\n}");
        assert_eq!(
            error.to_string(),
            "Ayar metni bozuk veya yarım kalmış (satır 3, sütun 1)."
        );
        // The English text stays available, but apart from the message.
        assert_eq!(error.detail(), Some("trailing comma at line 3 column 1"));
    }

    #[test]
    fn only_an_object_is_a_config() {
        for text in ["[]", "1", "null", "\"metin\""] {
            assert_eq!(error(text), ConfigError::NotAnObject);
        }
    }

    #[test]
    fn schema_version_is_required_and_checked_first() {
        let missing = error(r#"{"seed": 5}"#);
        assert_eq!(missing, ConfigError::MissingSchemaVersion);
        assert!(missing.to_string().contains("“schema_version” yok"));

        // The unknown key belongs to the newer layout and must not hide the real reason.
        let newer = error(r#"{"schema_version": 2, "yeni": true}"#);
        assert_eq!(newer, ConfigError::NewerSchema { found: 2 });
        assert!(newer.to_string().contains("daha yeni bir sürümüyle"));
        assert!(matches!(
            error(r#"{"schema_version": 5000000000}"#),
            ConfigError::NewerSchema { .. }
        ));

        assert_wrong_type(
            &error(r#"{"schema_version": "1"}"#),
            Field::SchemaVersion,
            "“Ayar biçimi sürümü” 1 olmalı; girilen değer: \"1\".",
        );
        assert!(matches!(
            &error(r#"{"schema_version": 0}"#),
            ConfigError::Invalid(errors) if errors[0].field == Field::SchemaVersion
        ));
    }

    #[test]
    fn wrong_types_name_the_setting_and_what_it_accepts() {
        for value in ["\"100\"", "-3", "20.5", "null", "5000000000"] {
            assert_wrong_type(
                &ball_error(&format!("\"goal\": {value}")),
                Field::Goal,
                &format!(
                    "“Hedef” 10 ile 22000 arasında bir tam sayı olmalı; girilen değer: {value}."
                ),
            );
        }
        assert_wrong_type(
            &ball_error(r#""gravity": true"#),
            Field::Gravity,
            "“Yerçekimi” 0 ile 3000 px/s² arasında bir sayı olmalı; girilen değer: true.",
        );
        assert_wrong_type(
            &error(r#"{"schema_version": 1, "seed": -1}"#),
            Field::Seed,
            "“Seed” 0 ile 18446744073709551615 arasında bir tam sayı olmalı; girilen değer: -1.",
        );
        assert!(matches!(
            error(r#"{"schema_version": 1, "seed": 18446744073709551616}"#),
            ConfigError::WrongType { error, .. } if error.field == Field::Seed
        ));
        assert_wrong_type(
            &error(r#"{"schema_version": 1, "texts": {"title": 5}}"#),
            Field::Title,
            "“Üst başlık” en fazla 60 karakterlik bir metin olmalı; girilen değer: 5.",
        );
    }

    #[test]
    fn numbers_too_large_for_the_type_are_refused() {
        assert!(matches!(
            ball_error(r#""gravity": 1e300"#),
            ConfigError::WrongType { error, .. } if error.field == Field::Gravity
        ));
        assert!(matches!(
            ball_error(r#""gravity": 1e999"#),
            ConfigError::Malformed { .. }
        ));
    }

    #[test]
    fn wrong_choices_list_the_valid_ones() {
        let message = "“Çoğalma kuralı” şunlardan biri olmalı: \
                       plus_one, plus_two, plus_three, double_total; girilen değer: ";
        for value in [r#""x5""#, "2", r#"{"plus_one":3}"#] {
            assert_wrong_type(
                &ball_error(&format!("\"spawn_rule\": {value}")),
                Field::SpawnRule,
                &format!("{message}{value}."),
            );
        }
        for value in [r#""döner""#, r#""Spin""#, "0", "null"] {
            assert_wrong_type(
                &ball_error(&format!("\"blade_motion\": {value}")),
                Field::BladeMotion,
                &format!(
                    "“Kol hareketi” şunlardan biri olmalı: spin, opposed, scissors, press; \
                     girilen değer: {value}."
                ),
            );
        }
        for value in [r#""retro""#, r#""Neon""#, "1", "null"] {
            assert_wrong_type(
                &error(&format!(r#"{{"schema_version": 1, "look": {value}}}"#)),
                Field::Look,
                &format!("“Görünüm” şunlardan biri olmalı: neon, normal; girilen değer: {value}."),
            );
        }
        for value in [r#""ball_multiplier""#, r#"{"pong":{}}"#, "{}", "3", "null"] {
            assert_wrong_type(
                &error(&format!(r#"{{"schema_version": 1, "mode": {value}}}"#)),
                Field::Mode,
                &format!(
                    "“Oyun modu” {{\"ball_multiplier\": {{ ... }}}} biçiminde olmalı; \
                     girilen değer: {value}."
                ),
            );
        }
    }

    #[test]
    fn groups_have_to_be_objects() {
        for value in [r#"["glass",0.5]"#, "[]", "null", "1"] {
            assert_wrong_type(
                &error(&format!(r#"{{"schema_version": 1, "sound": {value}}}"#)),
                Field::Sound,
                &format!(
                    "“Ses” süslü parantez içinde yazılmış ayarlardan oluşmalı; \
                     girilen değer: {value}."
                ),
            );
        }
    }

    #[test]
    fn typing_mistakes_in_names_are_reported_with_their_place() {
        for (error, name) in [
            (error(r#"{"schema_version": 1, "sed": 5}"#), "sed"),
            (
                error(r#"{"schema_version": 1, "sound.volume": 1}"#),
                "sound.volume",
            ),
            (
                error(r#"{"schema_version": 1, "sound": {"volum": 1}}"#),
                "sound.volum",
            ),
            (ball_error(r#""goall": 100"#), "mode.ball_multiplier.goall"),
        ] {
            assert!(
                matches!(&error, ConfigError::UnknownField { path, .. } if path == name),
                "{error:?}"
            );
            assert_eq!(
                error.to_string(),
                format!("“{name}” adında bir ayar yok. Yazımını kontrol et.")
            );
            assert!(error.detail().unwrap().contains("unknown field"));
        }
    }

    #[test]
    fn a_setting_written_twice_is_refused() {
        let error = ball_error("\"goal\": 20,\n\"goal\": 30");
        assert!(
            matches!(error, ConfigError::DuplicateField { line: 2, .. }),
            "{error:?}"
        );
        assert!(error.to_string().contains("iki kez yazılmış"));
    }

    #[test]
    fn unusable_values_are_neither_read_nor_written() {
        let error = ball_error(r#""goal": 1050, "bounce": 1.5"#);
        assert_eq!(
            error.to_string(),
            "“Zıplama” 0 ile 1 arasında bir sayı olmalı; girilen değer: 1,5.\n\
             “Hedef” (1050), “En fazla top” değerinden (1000) büyük olamaz; \
             yoksa hedefe hiç ulaşılamaz."
        );
        assert_eq!(error.detail(), None);

        // JSON has no NaN; writing it would produce a text that cannot be read back.
        let mut config = ProjectConfig::default();
        config.sound.volume = f32::NAN;
        assert!(matches!(config.to_json(), Err(ConfigError::Invalid(_))));
    }

    #[test]
    fn long_input_is_shortened_in_messages() {
        let long = "ş".repeat(5000);
        for error in [
            ball_error(&format!("\"goal\": \"{long}\"")),
            ball_error(&format!("\"{long}\": 1")),
        ] {
            let message = error.to_string();
            assert!(message.contains('…'));
            assert!(message.chars().count() < 200, "{message}");
        }
    }
}
