//! Tells what opening settings of an older version had to change.

use sekans_config::{Field, ProjectConfig, styles::Value};
use serde_json::Value as Json;

use super::ball;
use crate::panel::unit::Unit;

/// Sizes of the arms that were allowed in version 1 and had to shrink, as a Turkish sentence.
/// `config` is what the text was read as.
pub fn changes(text: &str, config: &ProjectConfig) -> Option<String> {
    let json: Json = serde_json::from_str(text).ok()?;
    if json.get("schema_version")?.as_u64()? != 1 {
        return None;
    }
    let old = json.pointer("/mode/ball_multiplier")?;
    let mut changes = Vec::new();
    for (setting, value) in ball(config).arms.iter() {
        if let Value::Number(new) = value
            && let Some(old) = old.get(format!("blade_{}", setting.id))
            && let Some(old) = old.as_f64()
            && old as f32 != new
        {
            let unit = Unit::of(Field::ArmSetting(setting));
            let write = |value| unit.format(unit.show(value));
            changes.push(format!(
                "“{}” {} yerine {}",
                setting.name,
                write(old),
                write(f64::from(new))
            ));
        }
    }
    (!changes.is_empty()).then(|| {
        format!(
            "Eski sürümle kaydedilen bu ayarlarda yeni sınırlara sığmayan değerler küçültüldü: {}.",
            changes.join(", ")
        )
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A press as version 1 stored it.
    pub fn old_press(length: f32) -> String {
        format!(
            r#"{{"schema_version": 1, "mode": {{"ball_multiplier": {{"goal": 200, "max_balls": 200,
            "ball_radius": 9.0, "blade_motion": "press", "blade_length": {length},
            "blade_thickness": 16.0, "blade_speed": 0.8}}}}}}"#
        )
    }

    #[test]
    fn only_what_had_to_shrink_is_mentioned() {
        let changes = |text: &str| changes(text, &ProjectConfig::from_json(text).unwrap());
        assert_eq!(changes(&old_press(280.0)), None);
        assert_eq!(changes(&ProjectConfig::default().to_json().unwrap()), None);
        let said = changes(&old_press(600.0)).unwrap();
        assert!(said.contains("“Kol uzunluğu” 600 px yerine "), "{said}");
        assert!(!said.contains("Kol kalınlığı"), "{said}");
    }
}
