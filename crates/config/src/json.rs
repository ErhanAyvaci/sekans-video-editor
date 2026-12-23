use std::collections::BTreeSet;
use std::fmt;

use sekans_styles::{self as styles, ArmConfig, Kind, Setting};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeMap as _;
use serde::{Deserialize, Deserializer, Serializer};
use serde_json::{Map, Value};

use crate::field::Rule;
use crate::{BallMultiplierConfig, Field, FieldError, GameConfig, ProjectConfig, SCHEMA_VERSION};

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
    ///
    /// Also reads older layouts. Arms from back then that are too long or too thick by now get the
    /// largest size that is allowed.
    pub fn from_json(text: &str) -> Result<Self, ConfigError> {
        let mut json: Value =
            serde_json::from_str(text).map_err(|error| ConfigError::Malformed {
                line: error.line(),
                column: error.column(),
                detail: error.to_string(),
            })?;
        let version = check_schema_version(&json)?;
        // `json` has lost them already.
        serde_json::from_str::<UniqueKeys>(text).map_err(|error| ConfigError::DuplicateField {
            line: error.line(),
            column: error.column(),
            detail: error.to_string(),
        })?;
        let is_old = version == 1;
        if is_old {
            upgrade(&mut json);
        }
        check_groups(&json)?;

        // The arms depend on the size of the balls, so they come last.
        let arms = game_object(&mut json).and_then(|game| game.remove("arms"));
        // As text again: a `Value` would turn numbers that are too large into infinity.
        let rest = json.to_string();
        let mut reader = serde_json::Deserializer::from_str(&rest);
        let mut config: Self = serde_path_to_error::deserialize(&mut reader)
            .map_err(|error| explain(&error.path().to_string(), error.inner(), &json))?;
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        game.arms = read_arms(arms.as_ref(), game.ball_radius)?;
        if is_old {
            shrink_arms(game);
        }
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
fn check_schema_version(json: &Value) -> Result<u64, ConfigError> {
    let object = json.as_object().ok_or(ConfigError::NotAnObject)?;
    let version = object
        .get("schema_version")
        .ok_or(ConfigError::MissingSchemaVersion)?;
    match version.as_u64() {
        Some(found) if found > u64::from(SCHEMA_VERSION) => Err(ConfigError::NewerSchema { found }),
        Some(found) => Ok(found),
        None => Err(wrong_type(
            Field::SchemaVersion,
            version,
            "expected an unsigned integer",
        )),
    }
}

fn game_object(json: &mut Value) -> Option<&mut Map<String, Value>> {
    json.pointer_mut("/mode/ball_multiplier")?.as_object_mut()
}

/// Brings the layout of version 1 into the current one. Settings that the chosen style does not
/// have were ignored and are dropped.
fn upgrade(json: &mut Value) {
    /// Setting of a style and where it was. New styles have nothing to do here.
    const OLD: [(&str, &str); 7] = [
        ("style", "blade_motion"),
        ("count", "blade_count"),
        ("speed", "blade_speed"),
        ("length", "blade_length"),
        ("thickness", "blade_thickness"),
        ("duration", "squeeze_duration"),
        ("direction", "press_direction"),
    ];
    json["schema_version"] = SCHEMA_VERSION.into();
    let Some(game) = game_object(json) else {
        return;
    };
    let mut arms = Map::new();
    for (id, old) in OLD {
        if let Some(value) = game.remove(old) {
            arms.insert(id.to_owned(), value);
        }
    }
    let style = match arms.get("style") {
        None => Some(styles::ALL[0]),
        Some(value) => value.as_str().and_then(styles::find),
    };
    if let Some(style) = style {
        arms.entry("duration").or_insert(2.0.into());
        arms.retain(|id, _| id == "style" || style.settings.iter().any(|s| s.id == id));
    }
    // The defaults of back then. Together with the radius, everything else was valid; the others
    // set the pace of the game.
    game.entry("ball_radius").or_insert(9.0.into());
    game.entry("ball_cooldown").or_insert(0.25.into());
    game.entry("time_limit").or_insert(45.0.into());
    // Back then every goal ended with a burst.
    game.entry("burst_condition")
        .or_insert("goal_reached".into());
    // Whoever already wrote them by hand knows better.
    game.entry("arms").or_insert(Value::Object(arms));
}

/// Sizes that were allowed in version 1 may be too large by now.
fn shrink_arms(game: &mut BallMultiplierConfig) {
    for (setting, value) in game.arms.clone().iter() {
        if let ("length" | "thickness", styles::Value::Number(value)) = (setting.id, value)
            && let Some(range) = game.arms.number_range(setting, game.ball_radius)
        {
            let value = value.min(*range.end()).max(*range.start());
            game.arms.set(setting.id, value);
        }
    }
}

/// Reads the arms, which have different keys for each style.
fn read_arms(json: Option<&Value>, ball_radius: f32) -> Result<ArmConfig, ConfigError> {
    let empty = Map::new();
    let json = json.and_then(Value::as_object).unwrap_or(&empty);
    let style = match json.get("style") {
        None => styles::ALL[0],
        Some(value) => value
            .as_str()
            .and_then(styles::find)
            .ok_or_else(|| wrong_type(Field::ArmStyle, value, "unknown style"))?,
    };
    let mut arms = ArmConfig::new(style, ball_radius);
    // In the order of the style: missing settings may depend on those before them.
    for setting in style.settings {
        if let Some(value) = json.get(setting.id) {
            let read = read_value(setting, value).ok_or_else(|| {
                wrong_type(
                    Field::ArmSetting(setting),
                    value,
                    "unusable for this setting",
                )
            })?;
            arms.change(setting.id, read, ball_radius);
        }
    }
    let is_known = |key: &str| key == "style" || style.settings.iter().any(|s| s.id == key);
    match json.keys().find(|key| !is_known(key)) {
        Some(key) => Err(ConfigError::UnknownField {
            path: format!("{}.{key}", Field::Arms.path()),
            detail: format!("unknown field `{key}` for the style `{}`", style.id),
        }),
        None => Ok(arms),
    }
}

fn read_value(setting: &Setting, json: &Value) -> Option<styles::Value> {
    Some(match setting.kind {
        Kind::Count(_) => styles::Value::Count(json.as_u64()?.try_into().ok()?),
        Kind::Number(..) => {
            let value = json.as_f64()? as f32;
            styles::Value::Number(value.is_finite().then_some(value)?)
        }
        Kind::Choice(choices) => {
            let id = json.as_str()?;
            styles::Value::Choice(choices.iter().find(|choice| choice.id == id)?.id)
        }
    })
}

pub(crate) fn write_arms<S: Serializer>(arms: &ArmConfig, to: S) -> Result<S::Ok, S::Error> {
    let mut map = to.serialize_map(Some(1 + arms.style().settings.len()))?;
    map.serialize_entry("style", arms.style().id)?;
    for (setting, value) in arms.iter() {
        match value {
            styles::Value::Count(value) => map.serialize_entry(setting.id, &value)?,
            styles::Value::Number(value) => map.serialize_entry(setting.id, &value)?,
            styles::Value::Choice(id) => map.serialize_entry(setting.id, id)?,
        }
    }
    map.end()
}

/// Reads any JSON and fails if an object has the same key twice.
struct UniqueKeys;

impl<'de> Deserialize<'de> for UniqueKeys {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for UniqueKeys {
    type Value = Self;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self, A::Error> {
        while items.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self, A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = entries.next_key::<String>()? {
            if keys.contains(&key) {
                return Err(de::Error::custom(format!("duplicate field `{key}`")));
            }
            keys.insert(key);
            entries.next_value::<Self>()?;
        }
        Ok(self)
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
        BurstCondition, Look, SoundConfig, SpawnRule, SqueezeEffect, TextConfig, Timbre, limits,
    };

    fn error(text: &str) -> ConfigError {
        ProjectConfig::from_json(text).expect_err(text)
    }

    /// Error for a setting inside "Top Katlama".
    fn ball_error(setting: &str) -> ConfigError {
        error(&format!(
            r#"{{"schema_version": 2, "mode": {{"ball_multiplier": {{{setting}}}}}}}"#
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

        let mut arms = ArmConfig::new(styles::find("press").unwrap(), 4.3);
        arms.set("direction", "from_sides");
        arms.set("duration", 3.3);
        arms.set("length", 123.4);
        arms.set("thickness", 33.3);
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
                arms,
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
    fn every_style_survives_the_round_trip() {
        for style in styles::ALL {
            for mut arms in ArmConfig::variants(style, 9.0) {
                for (setting, value) in arms.clone().iter() {
                    match value {
                        styles::Value::Count(value) => arms.set(setting.id, value - 1),
                        styles::Value::Number(value) => arms.set(setting.id, value * 0.77),
                        styles::Value::Choice(_) => {}
                    }
                }
                let mut config = ProjectConfig::default();
                let GameConfig::BallMultiplier(game) = &mut config.mode;
                game.arms = arms;
                round_trip(&config);
            }
        }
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
            let mut game = BallMultiplierConfig::default();
            change(&mut game);
            round_trip(&ProjectConfig {
                mode: GameConfig::BallMultiplier(game),
                ..Default::default()
            });
        };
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
        let config = ProjectConfig::from_json(r#"{"schema_version": 2}"#);
        assert_eq!(config, Ok(ProjectConfig::default()));
        let config = config.unwrap();
        assert_eq!(config.look, Look::Neon);
        let GameConfig::BallMultiplier(ball) = config.mode;
        assert_eq!(ball.arms.style().id, "spin");
        assert_eq!(ball.arms.number("length"), 360.0);
        assert_eq!(ball.squeeze_effect, SqueezeEffect::Squash);
        assert_eq!(ball.burst_condition, BurstCondition::CircleFull);

        let config = ProjectConfig::from_json(
            r#"{"schema_version": 2, "mode": {"ball_multiplier": {"goal": 500}}, "texts": {}}"#,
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
        assert_eq!((game.goal, game.arms.style().id), (900, "scissors"));
        let numbers = ["length", "thickness", "duration"].map(|id| game.arms.number(id));
        assert_eq!(numbers, [280.0, 16.0, 3.0]);
        assert_eq!(game.burst_condition, BurstCondition::GoalReached);
        assert_eq!(game.squeeze_effect, SqueezeEffect::Squash);
    }

    fn old_game(settings: &str) -> Result<BallMultiplierConfig, ConfigError> {
        let text =
            format!(r#"{{"schema_version": 1, "mode": {{"ball_multiplier": {{{settings}}}}}}}"#);
        ProjectConfig::from_json(&text).map(|config| {
            assert_eq!(config.schema_version, SCHEMA_VERSION);
            let GameConfig::BallMultiplier(game) = config.mode;
            game
        })
    }

    #[test]
    fn only_files_from_before_the_burst_condition_burst_at_every_goal() {
        use BurstCondition::{CircleFull, GoalReached};
        for (version, setting, expected) in [
            (1, "", GoalReached),
            (1, r#""burst_condition": "circle_full""#, CircleFull),
            (1, r#""burst_condition": "goal_reached""#, GoalReached),
            (2, "", CircleFull),
            (2, r#""burst_condition": "goal_reached""#, GoalReached),
        ] {
            let config = ProjectConfig::from_json(&format!(
                r#"{{"schema_version": {version}, "mode": {{"ball_multiplier": {{{setting}}}}}}}"#
            ));
            let GameConfig::BallMultiplier(game) = config.unwrap().mode;
            assert_eq!(game.burst_condition, expected, "{version}: {setting}");
        }
    }

    #[test]
    fn the_videos_that_the_user_liked_open() {
        for (text, style, look) in [
            (
                include_str!("../tests/old/neon-doner.json"),
                "spin",
                Look::Neon,
            ),
            (
                include_str!("../tests/old/neon-makas.json"),
                "scissors",
                Look::Neon,
            ),
            (
                include_str!("../tests/old/neon-pres.json"),
                "press",
                Look::Neon,
            ),
            (
                include_str!("../tests/old/normal-doner.json"),
                "spin",
                Look::Normal,
            ),
        ] {
            let config = ProjectConfig::from_json(text).unwrap();
            assert_eq!(config.look, look);
            let GameConfig::BallMultiplier(game) = &config.mode;
            assert_eq!(game.arms.style().id, style);
            assert!(game.bursts_at_goal(), "as in the video");
            let sizes = ["length", "thickness"].map(|id| game.arms.number(id));
            assert_eq!(sizes, [280.0, 16.0]);
            match style {
                "spin" => {
                    let turning = (game.arms.count("count"), game.arms.number("speed"));
                    assert_eq!(turning, (6, 0.8));
                }
                _ => assert_eq!(game.arms.number("duration"), 2.0),
            }
            round_trip(&config);
        }
    }

    #[test]
    fn old_arms_that_are_too_large_shrink_to_what_fits() {
        for (settings, length, thickness) in [
            (
                r#""blade_motion": "press", "blade_length": 600.0"#,
                485.0,
                44.0,
            ),
            (
                r#""blade_motion": "press", "press_direction": "from_sides", "blade_length": 742.0,
                   "blade_thickness": 60.0"#,
                706.0,
                60.0,
            ),
            (
                r#""blade_motion": "opposed", "blade_length": 360.0"#,
                320.0,
                16.0,
            ),
            (
                r#""blade_length": 600.0, "blade_thickness": 50.0"#,
                378.4,
                40.0,
            ),
        ] {
            let game = old_game(settings).unwrap();
            let sizes = ["length", "thickness"].map(|id| game.arms.number(id));
            assert_eq!(sizes, [length, thickness], "{settings}");
        }
        // Everything else is still checked.
        assert!(matches!(
            old_game(r#""blade_count": 13"#),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn old_files_with_as_many_balls_as_possible_open() {
        // The most that each of them could have, also with the size of the balls left out.
        for (settings, most) in [
            (r#""blade_motion": "spin""#, 1086),
            (r#""blade_count": 12, "blade_thickness": 40.0"#, 1086),
            (r#""blade_motion": "opposed""#, 1086),
            (r#""blade_motion": "scissors""#, 1086),
            (r#""blade_motion": "press""#, 1008),
            (
                r#""blade_motion": "press", "press_direction": "from_sides",
                   "blade_thickness": 60.0, "blade_length": 742.0"#,
                1086,
            ),
        ] {
            let game = old_game(&format!(
                r#"{settings}, "goal": {most}, "max_balls": {most}"#
            ));
            let game = game.unwrap();
            assert_eq!((game.goal, game.ball_radius), (most, 9.0));
        }
        for (radius, most) in [(2.0, 22_000), (4.0, 5500), (18.0, 271), (40.0, 55)] {
            let game = |version: u32| {
                ProjectConfig::from_json(&format!(
                    r#"{{"schema_version": {version}, "mode": {{"ball_multiplier": {{
                        "ball_radius": {radius}, "goal": {most}, "max_balls": {most}}}}}}}"#
                ))
            };
            assert!(game(1).is_ok(), "{radius} px");
            assert!(game(2).is_ok(), "{radius} px");
        }
    }

    #[test]
    fn new_arms_that_are_too_large_are_refused() {
        for arms in [
            r#""style": "press", "length": 600.0"#,
            r#""style": "opposed", "length": 360.0"#,
            r#""thickness": 50.0"#,
        ] {
            let error = ball_error(&format!(r#""arms": {{{arms}}}"#));
            assert!(
                matches!(&error, ConfigError::Invalid(errors) if errors.len() == 1),
                "{error:?}"
            );
        }
    }

    #[test]
    fn old_settings_of_other_arms_are_dropped() {
        // They were always written, but never checked.
        let game = old_game(
            r#""blade_motion": "press", "press_direction": "from_sides", "blade_count": 99,
               "blade_speed": 77.0"#,
        );
        let game = game.unwrap();
        assert_eq!(game.arms.choice("direction"), "from_sides");
        assert_eq!(game.arms.get("count"), None);
        assert!(old_game(r#""squeeze_duration": 0.0"#).is_ok());
        // The current layout has no such names.
        let error = ball_error(r#""blade_count": 6"#);
        assert!(matches!(error, ConfigError::UnknownField { .. }));
    }

    #[test]
    fn missing_arm_settings_fit_the_others() {
        let text = |arms: &str| {
            format!(
                r#"{{"schema_version": 2, "mode": {{"ball_multiplier": {{"ball_radius": 18.0,
                "goal": 100, "max_balls": 100, "arms": {{{arms}}}}}}}}}"#
            )
        };
        for (arms, length) in [
            ("", 340.0),
            (r#""style": "press""#, 360.0),
            (r#""style": "press", "direction": "from_sides""#, 640.0),
        ] {
            let config = ProjectConfig::from_json(&text(arms)).unwrap();
            let GameConfig::BallMultiplier(game) = config.mode;
            assert_eq!(game.arms.number("length"), length, "{arms}");
        }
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
        let newer = error(r#"{"schema_version": 3, "yeni": true}"#);
        assert_eq!(newer, ConfigError::NewerSchema { found: 3 });
        assert!(newer.to_string().contains("daha yeni bir sürümüyle"));
        assert!(matches!(
            error(r#"{"schema_version": 5000000000}"#),
            ConfigError::NewerSchema { .. }
        ));

        assert_wrong_type(
            &error(r#"{"schema_version": "1"}"#),
            Field::SchemaVersion,
            "“Ayar biçimi sürümü” 2 olmalı; girilen değer: \"1\".",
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
                    "“Hedef” 10 ile 33200 arasında bir tam sayı olmalı; girilen değer: {value}."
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
                &ball_error(&format!(r#""arms": {{"style": {value}}}"#)),
                Field::ArmStyle,
                &format!(
                    "“Kol hareketi” şunlardan biri olmalı: {}; girilen değer: {value}.",
                    styles::ALL
                        .iter()
                        .map(|style| style.id)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        for value in [r#""wood""#, r#""Neon""#, "1", "null"] {
            assert_wrong_type(
                &error(&format!(r#"{{"schema_version": 2, "look": {value}}}"#)),
                Field::Look,
                &format!(
                    "“Görünüm” şunlardan biri olmalı: neon, normal, candy, glass, metal, \
                     retro; girilen değer: {value}."
                ),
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
    fn wrong_arm_settings_name_the_setting() {
        let turning = Field::ArmSetting(&styles::ALL[0].settings[0]);
        assert_wrong_type(
            &ball_error(r#""arms": {"count": 2.5}"#),
            turning,
            "“Kol sayısı” 0 ile 12 arasında bir tam sayı olmalı; girilen değer: 2.5.",
        );
        // Also under the old name.
        let error = old_game(r#""blade_count": "x""#).unwrap_err();
        assert!(matches!(error, ConfigError::WrongType { error, .. } if error.field == turning));
        let press = styles::find("press").unwrap();
        assert_wrong_type(
            &ball_error(r#""arms": {"style": "press", "direction": "from_below"}"#),
            Field::ArmSetting(&press.settings[0]),
            "“Pres yönü” şunlardan biri olmalı: from_top, from_sides; \
             girilen değer: \"from_below\".",
        );
        assert_wrong_type(
            &ball_error(r#""arms": ["spin"]"#),
            Field::Arms,
            "“Kollar” süslü parantez içinde yazılmış ayarlardan oluşmalı; \
             girilen değer: [\"spin\"].",
        );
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
            (
                ball_error(r#""arms": {"style": "press", "count": 3}"#),
                "mode.ball_multiplier.arms.count",
            ),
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
