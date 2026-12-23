use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::{Problem, Project, SCHEMA_VERSION};

/// The JSON text could not be turned into a usable project, or the project cannot be saved.
///
/// `Display` gives the Turkish message shown to the user. [`detail`](Self::detail) gives the raw
/// text of the JSON reader, which belongs in a log or behind a "details" button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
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
    /// The same key is written twice.
    DuplicateField {
        line: usize,
        column: usize,
        detail: String,
    },
    /// A key that does not exist.
    UnknownField {
        path: String,
        detail: String,
    },
    /// `path` is where the key is missing, empty for the project itself.
    MissingField {
        path: String,
        detail: String,
    },
    /// A value of the wrong type, or a choice that does not exist.
    WrongType {
        path: String,
        detail: String,
    },
    /// The settings of a simulation cannot be used. `message` is that of
    /// [`ConfigError`](sekans_config::ConfigError).
    Simulation {
        path: String,
        message: String,
    },
    /// Readable, but [`Project::validate`] found these problems.
    Invalid(Vec<Problem>),
}

impl ProjectError {
    /// Raw technical text behind the message, if there is any.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Malformed { detail, .. }
            | Self::DuplicateField { detail, .. }
            | Self::UnknownField { detail, .. }
            | Self::MissingField { detail, .. }
            | Self::WrongType { detail, .. } => Some(detail),
            _ => None,
        }
    }
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { line, column, .. } => write!(
                f,
                "Proje dosyası bozuk veya yarım kalmış (satır {line}, sütun {column})."
            ),
            Self::NotAnObject => {
                f.write_str("Bu dosya Sekans projesi değil: süslü parantezle başlamalı.")
            }
            Self::MissingSchemaVersion => {
                f.write_str("Projede “schema_version” yok; Sekans projesi olmayabilir.")
            }
            Self::NewerSchema { found } => write!(
                f,
                "Bu proje Sekans'ın daha yeni bir sürümüyle kaydedilmiş (proje biçimi {found}, \
                 desteklenen {SCHEMA_VERSION}). Uygulamayı güncelle."
            ),
            Self::DuplicateField { line, column, .. } => write!(
                f,
                "Projede aynı alan iki kez yazılmış (ikincisi satır {line}, sütun {column})."
            ),
            Self::UnknownField { path, .. } => {
                write!(f, "Projede tanınmayan bir alan var: “{}”.", shorten(path))
            }
            Self::MissingField { path, detail } => {
                let field = detail.split('`').nth(1).unwrap_or("?");
                let dot = if path.is_empty() { "" } else { "." };
                write!(f, "Projede bir alan eksik: “{path}{dot}{field}”.")
            }
            Self::WrongType { path, .. } => {
                write!(f, "Projede “{}” alanının değeri geçersiz.", shorten(path))
            }
            Self::Simulation { path, message } => {
                write!(f, "Simülasyon ayarı okunamadı ({path}): {message}")
            }
            Self::Invalid(problems) => {
                for (index, problem) in problems.iter().enumerate() {
                    if index > 0 {
                        f.write_str("\n")?;
                    }
                    write!(f, "{}: {problem}", problem.item)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ProjectError {}

impl Project {
    /// Reads and validates a project, also one in an older layout. Every field is required.
    pub fn from_json(text: &str) -> Result<Self, ProjectError> {
        let mut json: Value =
            serde_json::from_str(text).map_err(|error| ProjectError::Malformed {
                line: error.line(),
                column: error.column(),
                detail: error.to_string(),
            })?;
        let version = check_schema_version(&json)?;
        // `json` has lost them already.
        serde_json::from_str::<UniqueKeys>(text).map_err(|error| ProjectError::DuplicateField {
            line: error.line(),
            column: error.column(),
            detail: error.to_string(),
        })?;
        if version < 2 {
            separate_boxes(&mut json)?;
        }
        let project: Self = serde_path_to_error::deserialize(json)
            .map_err(|error| explain(error.path().to_string(), error.inner().to_string()))?;
        project.validate().map_err(ProjectError::Invalid)?;
        Ok(project)
    }

    /// Writes the project as readable JSON. Fails only for a project that
    /// [`from_json`](Self::from_json) would refuse.
    pub fn to_json(&self) -> Result<String, ProjectError> {
        self.validate().map_err(ProjectError::Invalid)?;
        Ok(serde_json::to_string_pretty(self).expect("a valid project always fits into JSON"))
    }
}

/// Returns the version. Comes first, because a newer layout may differ in every other way.
fn check_schema_version(json: &Value) -> Result<u64, ProjectError> {
    let object = json.as_object().ok_or(ProjectError::NotAnObject)?;
    let version = object
        .get("schema_version")
        .ok_or(ProjectError::MissingSchemaVersion)?;
    match version.as_u64() {
        Some(found) if found > u64::from(SCHEMA_VERSION) => {
            Err(ProjectError::NewerSchema { found })
        }
        Some(found) if found > 0 => Ok(found),
        _ => Err(ProjectError::WrongType {
            path: "schema_version".to_owned(),
            detail: format!("there is no version {version}"),
        }),
    }
}

/// Turns version 1 into version 2. There, the box was one of the styles of a text. Whatever does not
/// look as expected stays as it is, for the reader to complain about.
fn separate_boxes(json: &mut Value) -> Result<(), ProjectError> {
    json["schema_version"] = 2.into();
    let texts = json.get_mut("texts").and_then(Value::as_array_mut);
    for (index, text) in texts.into_iter().flatten().enumerate() {
        let Some(text) = text.as_object_mut() else {
            continue;
        };
        if text.contains_key("boxed") {
            return Err(ProjectError::UnknownField {
                path: format!("texts[{index}].boxed"),
                detail: "unknown field `boxed` in version 1".to_owned(),
            });
        }
        let boxed = text.get("style").is_some_and(|style| style == "boxed");
        if boxed {
            text.insert("style".to_owned(), "plain".into());
        }
        text.insert("boxed".to_owned(), boxed.into());
    }
    Ok(())
}

/// Sorts an error of the JSON reader at `path` by its text; Serde gives nothing else.
fn explain(path: String, detail: String) -> ProjectError {
    // For the project itself.
    let path = if path == "." { String::new() } else { path };
    if path.ends_with(".source.simulation") {
        let message = detail;
        ProjectError::Simulation { path, message }
    } else if detail.starts_with("unknown field") {
        ProjectError::UnknownField { path, detail }
    } else if detail.starts_with("missing field") {
        ProjectError::MissingField { path, detail }
    } else {
        ProjectError::WrongType { path, detail }
    }
}

/// Keeps strange content from flooding the message.
fn shorten(text: &str) -> String {
    const MAX_CHARS: usize = 60;
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Simulation settings go through their own reader and writer, which also know older layouts.
pub(crate) mod simulation {
    use std::sync::Arc;

    use sekans_config::ProjectConfig;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser};
    use serde_json::Value;

    pub fn serialize<S: Serializer>(config: &Arc<ProjectConfig>, to: S) -> Result<S::Ok, S::Error> {
        let text = config.to_json().map_err(ser::Error::custom)?;
        let json: Value = serde_json::from_str(&text).map_err(ser::Error::custom)?;
        json.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<ProjectConfig>, D::Error> {
        let json = Value::deserialize(from)?;
        ProjectConfig::from_json(&json.to_string())
            .map(Arc::new)
            .map_err(de::Error::custom)
    }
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sekans_config::{ArmConfig, GameConfig, ProjectConfig, styles};

    use super::*;
    use crate::{
        Animation, AnimationKind, Crop, Point, SoundKind, SoundLayer, Source, TextLayer, TextStyle,
    };

    /// Uses every field with a value that is not the default.
    fn project() -> Project {
        let mut config = ProjectConfig {
            seed: u64::MAX,
            ..ProjectConfig::default()
        };
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        game.bounce = 1.0 / 3.0;
        game.ball_radius = 4.3;
        game.arms = ArmConfig::new(styles::find("press").unwrap(), 4.3);

        let mut project = Project::new("Çok \"güzel\" \\ video 🎱");
        project.app_version = "0.0.1-eski".to_owned();
        project
            .add_clip(0, Source::Simulation(config.into()), 3000)
            .unwrap();
        let path = "C:\\Videolar\\ğüş.mp4".to_owned();
        project
            .add_clip(1, Source::Video { path }, u32::MAX)
            .unwrap();
        project.add_replay(1, 2900, 3000, 33).unwrap();
        project.set_clip_volume(1, 0.1).unwrap();
        project.set_clip_muted(2, true).unwrap();
        let crop = Crop {
            center: Point {
                x: 1.0 / 3.0,
                y: 0.7,
            },
            zoom: 1.1,
        };
        project.set_clip_crop(3, crop).unwrap();
        project
            .add_text(TextLayer {
                center: Point { x: 0.1, y: 1919.9 },
                size: 33.3,
                style: TextStyle::Neon,
                boxed: true,
                enter: Animation {
                    kind: AnimationKind::Pop,
                    frames: 12,
                },
                exit: Animation {
                    kind: AnimationKind::Slide,
                    frames: u32::MAX,
                },
                ..TextLayer::new("İki\nsatır", u64::MAX - 9, 9)
            })
            .unwrap();
        project
            .add_sound(SoundLayer {
                source_start: 7,
                volume: 1.9,
                fade_in: 3,
                fade_out: 4,
                transcript: "Merhaba".to_owned(),
                ..SoundLayer::new(SoundKind::Voice, "ses.wav", 100, 50)
            })
            .unwrap();
        // The saved counter is not simply the highest id plus one.
        let removed = project.add_text(TextLayer::new("a", 0, 1)).unwrap();
        project.remove_text(removed).unwrap();
        project
    }

    fn json() -> Value {
        serde_json::from_str(&project().to_json().unwrap()).unwrap()
    }

    /// Error after changing the JSON of a good project.
    fn error(change: impl FnOnce(&mut Value)) -> ProjectError {
        let mut json = json();
        change(&mut json);
        Project::from_json(&json.to_string()).unwrap_err()
    }

    #[test]
    fn projects_survive_the_round_trip() {
        for project in [Project::new(""), project()] {
            let json = project.to_json().unwrap();
            let read = Project::from_json(&json).unwrap();
            assert_eq!(read, project);
            assert_eq!(read.to_json().unwrap(), json);
        }
    }

    #[test]
    fn numbers_keep_every_bit() {
        // Files are read as 64 bit numbers first.
        let mut value = 0.013_f32;
        for _ in 0..2000 {
            value = (value * 1.7 + 0.1).fract();
            let written = serde_json::to_string(&value).unwrap();
            let read: Value = serde_json::from_str(&written).unwrap();
            assert_eq!(serde_json::from_value::<f32>(read).unwrap(), value);
        }
    }

    #[test]
    fn saved_ids_are_not_used_again() {
        let mut read = Project::from_json(&project().to_json().unwrap()).unwrap();
        assert_eq!(read.add_text(TextLayer::new("a", 0, 1)), Ok(7));
    }

    #[test]
    fn older_simulation_settings_are_upgraded() {
        let mut json = json();
        json["clips"][0]["source"]["simulation"] = serde_json::json!({"schema_version": 1});
        let read = Project::from_json(&json.to_string()).unwrap();
        let Source::Simulation(config) = &read.clips()[0].source else {
            panic!("no simulation");
        };
        assert_eq!(config.schema_version, sekans_config::SCHEMA_VERSION);
    }

    /// As version 1 has written it.
    const VERSION_1: &str = r#"{
        "schema_version": 1, "app_version": "0.1.0", "name": "Eski", "next_id": 4, "clips": [],
        "texts": [
            {"id": 1, "text": "Kutu", "start": 0, "length": 60, "center": {"x": 540.0, "y": 960.0},
             "size": 72.0, "style": "boxed", "enter": {"kind": "fade", "frames": 15},
             "exit": {"kind": "none", "frames": 0}},
            {"id": 2, "text": "Sade", "start": 5, "length": 60, "center": {"x": 540.0, "y": 300.0},
             "size": 72.0, "style": "plain", "enter": {"kind": "none", "frames": 0},
             "exit": {"kind": "none", "frames": 0}},
            {"id": 3, "text": "Neon", "start": 9, "length": 60, "center": {"x": 540.0, "y": 600.0},
             "size": 72.0, "style": "neon", "enter": {"kind": "none", "frames": 0},
             "exit": {"kind": "none", "frames": 0}}
        ],
        "sounds": []
    }"#;

    #[test]
    fn boxes_of_version_1_are_kept() {
        let project = Project::from_json(VERSION_1).unwrap();
        let texts = project.texts().iter();
        assert_eq!(
            texts
                .map(|text| (text.style, text.boxed))
                .collect::<Vec<_>>(),
            [
                (TextStyle::Plain, true),
                (TextStyle::Plain, false),
                (TextStyle::Neon, false)
            ]
        );
        let written = project.to_json().unwrap();
        assert!(written.contains("\"schema_version\": 2"));
        assert_eq!(Project::from_json(&written), Ok(project));
    }

    #[test]
    fn errors_in_version_1_are_named() {
        let message = |from: &str, to: &str| {
            let broken = VERSION_1.replacen(from, to, 1);
            assert_ne!(broken, VERSION_1);
            Project::from_json(&broken).unwrap_err().to_string()
        };
        for (from, to, expected) in [
            (
                r#""style": "boxed","#,
                "",
                "Projede bir alan eksik: “texts[0].style”.",
            ),
            (
                r#""style": "boxed""#,
                r#""style": 7"#,
                "Projede “texts[0].style” alanının değeri geçersiz.",
            ),
            (
                r#""style": "plain""#,
                r#""style": "plain", "boxed": true"#,
                "Projede tanınmayan bir alan var: “texts[1].boxed”.",
            ),
            (
                r#""texts": ["#,
                r#""texts": [5, "#,
                "Projede “texts[0]” alanının değeri geçersiz.",
            ),
            (
                r#""texts": ["#,
                r#""text": ["#,
                "Projede tanınmayan bir alan var: “text”.",
            ),
        ] {
            assert_eq!(message(from, to), expected);
        }
    }

    #[test]
    fn text_that_is_no_project_is_refused() {
        for text in ["", "{", "{\"schema_version\": 1", "abc", "{\"a\": 1e999}"] {
            let error = Project::from_json(text).unwrap_err();
            assert!(matches!(error, ProjectError::Malformed { .. }), "{text}");
            assert!(error.to_string().starts_with("Proje dosyası bozuk"));
            assert!(error.detail().is_some());
        }
        let good = project().to_json().unwrap();
        let half = good.char_indices().nth(good.chars().count() / 2).unwrap().0;
        let error = Project::from_json(&good[..half]).unwrap_err();
        assert!(matches!(error, ProjectError::Malformed { .. }));
        assert_eq!(Project::from_json("[]"), Err(ProjectError::NotAnObject));
        assert_eq!(
            Project::from_json("{}"),
            Err(ProjectError::MissingSchemaVersion)
        );
    }

    #[test]
    fn unknown_versions_are_refused() {
        // Nothing else in a newer file has to make sense.
        let newer = Project::from_json(r#"{"schema_version": 3, "x": 1}"#).unwrap_err();
        assert_eq!(newer, ProjectError::NewerSchema { found: 3 });
        assert!(newer.to_string().contains("Uygulamayı güncelle"));
        for version in [serde_json::json!(0), "1".into(), Value::Null] {
            let error = error(|json| json["schema_version"] = version);
            assert_eq!(
                error.to_string(),
                "Projede “schema_version” alanının değeri geçersiz."
            );
        }
    }

    #[test]
    fn unknown_missing_and_wrong_fields_are_named() {
        let message = |change: fn(&mut Value)| error(change).to_string();
        assert_eq!(
            message(|json| json["renk"] = 1.into()),
            "Projede tanınmayan bir alan var: “renk”."
        );
        assert_eq!(
            message(|json| json["clips"][1]["crop"]["zom"] = 1.into()),
            "Projede tanınmayan bir alan var: “clips[1].crop.zom”."
        );
        assert_eq!(
            message(|json| json["clips"][2]["source"]["video"]["x"] = 1.into()),
            "Projede tanınmayan bir alan var: “clips[2].source.video.x”."
        );
        assert_eq!(
            message(|json| {
                json.as_object_mut().unwrap().remove("next_id");
            }),
            "Projede bir alan eksik: “next_id”."
        );
        assert_eq!(
            message(|json| {
                json["texts"][0].as_object_mut().unwrap().remove("start");
            }),
            "Projede bir alan eksik: “texts[0].start”."
        );
        assert_eq!(
            message(|json| {
                json["texts"][0].as_object_mut().unwrap().remove("boxed");
            }),
            "Projede bir alan eksik: “texts[0].boxed”."
        );
        // A style of version 1.
        assert_eq!(
            message(|json| json["texts"][0]["style"] = "boxed".into()),
            "Projede “texts[0].style” alanının değeri geçersiz."
        );
        assert_eq!(
            message(|json| json["texts"][0]["start"] = 0.5.into()),
            "Projede “texts[0].start” alanının değeri geçersiz."
        );
        assert_eq!(
            message(|json| json["clips"][0]["end"] = (1_u64 << 32).into()),
            "Projede “clips[0].end” alanının değeri geçersiz."
        );
        assert_eq!(
            message(|json| json["texts"][0]["style"] = "dev".into()),
            "Projede “texts[0].style” alanının değeri geçersiz."
        );
        assert!(
            message(|json| json["clips"][0]["source"] = serde_json::json!({"resim": {}}))
                .contains("clips[0].source")
        );
    }

    #[test]
    fn a_field_written_twice_is_refused() {
        let text =
            project()
                .to_json()
                .unwrap()
                .replacen("\"speed\"", "\"muted\": false, \"speed\"", 1);
        let error = Project::from_json(&text).unwrap_err();
        assert!(matches!(error, ProjectError::DuplicateField { .. }));
        assert!(error.to_string().contains("iki kez"));
    }

    #[test]
    fn bad_simulation_settings_are_explained() {
        let error = error(|json| {
            json["clips"][1]["source"]["simulation"]["schema_version"] = 99.into();
        });
        let ProjectError::Simulation { path, message } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(path, "clips[1].source.simulation");
        assert!(message.contains("daha yeni bir sürümüyle"), "{message}");
        assert!(error.to_string().starts_with("Simülasyon ayarı okunamadı"));
    }

    #[test]
    fn readable_but_wrong_projects_are_refused() {
        let error = error(|json| {
            json["clips"][0]["speed"] = 10.into();
            json["sounds"][0]["volume"] = 1e300.into();
        });
        let message = error.to_string();
        assert!(message.contains("Klip 1: Hız %25"), "{message}");
        assert!(message.contains("\nSes 5: Ses düzeyi"), "{message}");
    }

    #[test]
    fn a_broken_project_is_not_saved() {
        let mut project = project();
        project.clips[0].volume = f32::NAN;
        assert!(matches!(project.to_json(), Err(ProjectError::Invalid(_))));
        project.clips[0].source = Source::Simulation(Arc::default());
        assert!(project.to_json().is_err());
    }
}
