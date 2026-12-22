//! Text form of settings that do not fit together yet.
//!
//! `ProjectConfig::to_json` refuses those, but what the user was working on should survive closing
//! the application. One line per setting, only ever read by this application.

use std::fmt::Debug;

use sekans_config::{
    BurstCondition, Field, Look, ProjectConfig, SpawnRule, SqueezeEffect, Timbre, styles,
};

use super::{Slot, ball, ball_mut, slot};

/// What the headers of all versions begin with.
const NAME: &str = "sekans-taslak ";
/// Version 1 knew three styles of the arms, whose settings stood among all the others.
const VERSION: u32 = 2;

/// Names in version 1, and what the settings of the styles are called now.
const OLD_STYLE: &str = "blade_motion";
const OLD_SETTINGS: [(&str, &str); 5] = [
    ("blade_count", "count"),
    ("blade_speed", "speed"),
    ("blade_length", "length"),
    ("blade_thickness", "thickness"),
    ("squeeze_duration", "duration"),
];

#[derive(Debug, PartialEq)]
pub struct Decoded {
    pub config: ProjectConfig,
    /// Whether some lines could not be used.
    pub is_damaged: bool,
}

pub fn encode(config: &ProjectConfig) -> String {
    let mut config = config.clone();
    let mut text = format!("{NAME}{VERSION}\n");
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
            Some(Slot::BurstCondition(value)) => format!("{value:?}"),
            Some(Slot::Look(value)) => format!("{value:?}"),
            Some(Slot::Timbre(value)) => format!("{value:?}"),
        };
        text += &format!("{}={value}\n", field.path());
    }
    text
}

/// Whether a later version of the application wrote this draft.
pub fn is_newer(text: &str) -> bool {
    version(text).is_some_and(|version| version > VERSION)
}

fn version(text: &str) -> Option<u32> {
    let version = text.lines().next()?.strip_prefix(NAME)?;
    version.trim().parse().ok()
}

/// Puts the settings of the draft over `base`. `None` when the text is not a draft; settings whose
/// lines make no sense keep the value of `base`.
pub fn decode(text: &str, base: &ProjectConfig) -> Option<Decoded> {
    let version = version(text).filter(|version| (1..=VERSION).contains(version))?;
    let mut config = base.clone();
    if version == 1 {
        // The only finale of that time.
        ball_mut(&mut config).burst_condition = BurstCondition::GoalReached;
    }
    let mut is_damaged = false;
    // Without their style nobody knows what the settings of the arms mean.
    let mut knows_style = true;
    for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
        let used = line.split_once('=').and_then(|(path, text)| {
            let field = find(&config, path)?;
            match field {
                Found::Style => {
                    let read = read_style(&mut config, text);
                    knows_style = read.is_some();
                    read
                }
                Found::Unused => Some(()),
                Found::Field(Field::ArmSetting(_)) if !knows_style => Some(()),
                Found::Field(field) => read(slot(&mut config, field)?, text),
            }
        });
        is_damaged |= used.is_none();
    }
    Some(Decoded { config, is_damaged })
}

enum Found {
    Style,
    Field(Field),
    /// Version 1 also stored the settings of the styles that were not chosen.
    Unused,
}

/// What a line is about. The style comes before its settings.
fn find(config: &ProjectConfig, path: &str) -> Option<Found> {
    let old = path.strip_prefix(&*Field::BallMultiplier.path());
    let old = old.and_then(|path| path.strip_prefix('.'));
    if path == Field::ArmStyle.path() || old == Some(OLD_STYLE) {
        return Some(Found::Style);
    }
    let old = OLD_SETTINGS.iter().find(|(name, _)| old == Some(name));
    if let Some((_, id)) = old {
        let mut settings = ball(config).arms.style().settings.iter();
        let setting = settings.find(|setting| setting.id == *id);
        return Some(setting.map_or(Found::Unused, |setting| {
            Found::Field(Field::ArmSetting(setting))
        }));
    }
    let mut fields = config.fields().into_iter();
    fields.find(|field| field.path() == path).map(Found::Field)
}

fn read_style(config: &mut ProjectConfig, text: &str) -> Option<()> {
    // Version 1 wrote "Press" for "press".
    let style = styles::find(&text.to_lowercase())?;
    let ball = ball_mut(config);
    if style != ball.arms.style() {
        ball.arms.change_style(style, ball.ball_radius);
    }
    Some(())
}

fn read(slot: Slot<'_>, text: &str) -> Option<()> {
    match slot {
        Slot::Seed(value) => *value = text.parse().ok()?,
        Slot::Count(value) => *value = text.parse().ok()?,
        Slot::Number(value) => {
            *value = text.parse().ok().filter(|new: &f32| new.is_finite())?;
        }
        Slot::Text(value) => text.clone_into(value),
        Slot::SpawnRule(value) => *value = named(&SpawnRule::ALL, text)?,
        Slot::ArmStyle(_) => {}
        Slot::Option(value, choices) => {
            *value = choices.iter().find(|choice| choice.id == text)?.id;
        }
        Slot::SqueezeEffect(value) => *value = named(&SqueezeEffect::ALL, text)?,
        Slot::BurstCondition(value) => *value = named(&BurstCondition::ALL, text)?,
        Slot::Look(value) => *value = named(&Look::ALL, text)?,
        Slot::Timbre(value) => *value = named(&Timbre::ALL, text)?,
    }
    Some(())
}

fn named<T: Copy + Debug>(all: &[T], name: &str) -> Option<T> {
    all.iter()
        .copied()
        .find(|value| format!("{value:?}") == name)
}

#[cfg(test)]
mod tests {
    use sekans_config::ArmConfig;

    use super::*;

    fn decoded(config: ProjectConfig) -> Option<Decoded> {
        Some(Decoded {
            config,
            is_damaged: false,
        })
    }

    #[test]
    fn every_setting_of_every_style_survives_the_round_trip() {
        for arms in styles::ALL
            .iter()
            .flat_map(|style| ArmConfig::variants(style, 9.0))
        {
            let mut config = ProjectConfig::default();
            ball_mut(&mut config).arms = arms;
            for field in config.fields() {
                match slot(&mut config, field) {
                    None | Some(Slot::ArmStyle(_) | Slot::Option(..)) => {}
                    Some(Slot::Seed(value)) => *value = u64::MAX,
                    Some(Slot::Count(value)) => *value += 40_001,
                    Some(Slot::Number(value)) => *value = (*value * 1.7).next_up(),
                    Some(Slot::Text(value)) => *value = format!("ğüş = {value} İı"),
                    Some(Slot::SpawnRule(value)) => *value = SpawnRule::DoubleTotal,
                    Some(Slot::SqueezeEffect(value)) => *value = SqueezeEffect::Swell,
                    Some(Slot::BurstCondition(value)) => *value = BurstCondition::GoalReached,
                    Some(Slot::Look(value)) => *value = Look::Normal,
                    Some(Slot::Timbre(value)) => *value = Timbre::Glass,
                }
            }
            assert!(config.validate().is_err(), "a draft is meant for these");
            let text = encode(&config);
            assert_eq!(decode(&text, &ProjectConfig::default()), decoded(config));
        }
    }

    #[test]
    fn a_draft_of_the_version_before_keeps_everything() {
        let base = ProjectConfig::default();
        let text = "sekans-taslak 1\nseed=7\nmode.ball_multiplier.goal=900\n\
                    mode.ball_multiplier.ball_radius=18\n\
                    mode.ball_multiplier.blade_motion=Press\n\
                    mode.ball_multiplier.blade_count=5\n\
                    mode.ball_multiplier.blade_speed=0.8\n\
                    mode.ball_multiplier.blade_length=600\n\
                    mode.ball_multiplier.blade_thickness=17\n\
                    mode.ball_multiplier.squeeze_duration=3\nlook=Normal\nsound.volume=0.4\n";
        let mut expected = base.clone();
        expected.seed = 7;
        expected.look = Look::Normal;
        expected.sound.volume = 0.4;
        let ball = ball_mut(&mut expected);
        (ball.goal, ball.ball_radius) = (900, 18.0);
        ball.burst_condition = BurstCondition::GoalReached;
        ball.arms
            .change_style(styles::find("press").unwrap(), ball.ball_radius);
        // Too long by now. That is shown and can be repaired, but nothing is changed secretly.
        ball.arms.set("length", 600.0);
        ball.arms.set("thickness", 17.0);
        ball.arms.set("duration", 3.0);
        assert_eq!(decode(text, &base), decoded(expected));
    }

    #[test]
    fn damaged_lines_keep_the_base_value() {
        let base = ProjectConfig::default();
        let good = "sekans-taslak 2\nmode.ball_multiplier.max_balls=20\n";
        let mut config = base.clone();
        ball_mut(&mut config).max_balls = 20;
        assert_eq!(decode(good, &base), decoded(config.clone()));
        for line in [
            "mode.ball_multiplier.goal=yedi",
            "mode.ball_multiplier.gravity=NaN",
            "sound.timbre=Keman",
            "bilinmeyen=3",
            "yarım",
            // The length belongs to the style that is not known.
            "mode.ball_multiplier.arms.style=yarin\nmode.ball_multiplier.arms.length=99",
        ] {
            let expected = Decoded {
                config: config.clone(),
                is_damaged: true,
            };
            let text = format!("{good}{line}");
            assert_eq!(decode(&text, &base), Some(expected), "{line}");
        }
        let others = [
            ("", false),
            ("{}", false),
            ("sekans-taslak 0\nseed=4", false),
            ("sekans-taslak 3\nseed=4", true),
        ];
        for (other, newer) in others {
            assert_eq!((decode(other, &base), is_newer(other)), (None, newer));
        }
        assert!(!is_newer(&encode(&base)));
    }
}
