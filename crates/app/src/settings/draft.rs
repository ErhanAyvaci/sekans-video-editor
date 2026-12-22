//! Text form of settings that do not fit together yet.
//!
//! `ProjectConfig::to_json` refuses those, but what the user was working on should survive closing
//! the application. One line per setting, only ever read by this application.

use std::fmt::Debug;

use sekans_config::{Look, ProjectConfig, SpawnRule, SqueezeEffect, Timbre, styles};

use super::{Slot, ball, slot};

const HEADER: &str = "sekans-taslak 1";

pub fn encode(config: &ProjectConfig) -> String {
    let mut config = config.clone();
    let mut text = format!("{HEADER}\n");
    for field in config.fields() {
        let value = match slot(&mut config, field) {
            None => continue,
            Some(Slot::Seed(value)) => value.to_string(),
            Some(Slot::Count(value)) => value.to_string(),
            Some(Slot::Number(value)) => value.to_string(),
            Some(Slot::Text(value)) => value.replace(['\n', '\r'], " "),
            Some(Slot::SpawnRule(value)) => format!("{value:?}"),
            Some(Slot::ArmStyle(arms)) => arms.style().id.to_owned(),
            Some(Slot::Option(value, _)) => (*value).to_owned(),
            Some(Slot::SqueezeEffect(value)) => format!("{value:?}"),
            Some(Slot::Look(value)) => format!("{value:?}"),
            Some(Slot::Timbre(value)) => format!("{value:?}"),
        };
        text += &format!("{}={value}\n", field.path());
    }
    text
}

/// Puts the settings of the draft over `base`. `None` when the text is not a draft; single lines
/// that make no sense are skipped.
pub fn decode(text: &str, base: &ProjectConfig) -> Option<ProjectConfig> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return None;
    }
    let mut config = base.clone();
    for (path, text) in lines.filter_map(|line| line.split_once('=')) {
        // The style comes before its settings.
        let field = config.fields().into_iter().find(|f| f.path() == path);
        let radius = ball(&config).ball_radius;
        let Some(slot) = field.and_then(|field| slot(&mut config, field)) else {
            continue;
        };
        match slot {
            Slot::Seed(value) => replace(value, text.parse().ok()),
            Slot::Count(value) => replace(value, text.parse().ok()),
            Slot::Number(value) => {
                replace(value, text.parse().ok().filter(|new: &f32| new.is_finite()));
            }
            Slot::Text(value) => text.clone_into(value),
            Slot::SpawnRule(value) => replace(value, named(&SpawnRule::ALL, text)),
            Slot::ArmStyle(arms) => {
                if let Some(style) = styles::find(text) {
                    arms.change_style(style, radius);
                }
            }
            Slot::Option(value, choices) => {
                let mut ids = choices.iter().map(|choice| choice.id);
                replace(value, ids.find(|id| *id == text));
            }
            Slot::SqueezeEffect(value) => replace(value, named(&SqueezeEffect::ALL, text)),
            Slot::Look(value) => replace(value, named(&Look::ALL, text)),
            Slot::Timbre(value) => replace(value, named(&Timbre::ALL, text)),
        }
    }
    Some(config)
}

fn replace<T>(value: &mut T, new: Option<T>) {
    if let Some(new) = new {
        *value = new;
    }
}

fn named<T: Copy + Debug>(all: &[T], name: &str) -> Option<T> {
    all.iter()
        .copied()
        .find(|value| format!("{value:?}") == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ball_mut;

    #[test]
    fn every_setting_survives_the_round_trip() {
        let mut config = ProjectConfig::default();
        ball_mut(&mut config)
            .arms
            .change_style(styles::find("press").unwrap(), 9.0);
        for field in config.fields() {
            match slot(&mut config, field) {
                None => {}
                Some(Slot::Seed(value)) => *value = u64::MAX,
                Some(Slot::Count(value)) => *value += 4001,
                Some(Slot::Number(value)) => *value = (*value * 1.7).next_up(),
                Some(Slot::Text(value)) => *value = format!("ğüş = {value} İı"),
                Some(Slot::SpawnRule(value)) => *value = SpawnRule::DoubleTotal,
                Some(Slot::ArmStyle(_)) => {}
                Some(Slot::Option(value, choices)) => *value = choices[1].id,
                Some(Slot::SqueezeEffect(value)) => *value = SqueezeEffect::Swell,
                Some(Slot::Look(value)) => *value = Look::Normal,
                Some(Slot::Timbre(value)) => *value = Timbre::Glass,
            }
        }
        assert!(config.validate().is_err(), "a draft is meant for these");
        let decoded = decode(&encode(&config), &ProjectConfig::default());
        assert_eq!(decoded, Some(config));
    }

    #[test]
    fn damaged_lines_keep_the_base_value() {
        let base = ProjectConfig::default();
        let text = format!(
            "{HEADER}\nmode.ball_multiplier.goal=yedi\nmode.ball_multiplier.gravity=NaN\n\
             sound.timbre=Keman\nbilinmeyen=3\nyarım\nmode.ball_multiplier.max_balls=20"
        );
        let mut expected = base.clone();
        ball_mut(&mut expected).max_balls = 20;
        assert_eq!(decode(&text, &base), Some(expected));
        for other in ["", "{}", "sekans-taslak 2\nseed=4"] {
            assert_eq!(decode(other, &base), None);
        }
    }
}
