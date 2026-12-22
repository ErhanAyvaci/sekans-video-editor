use std::fmt;
use std::ops::RangeInclusive;

use serde::Serialize;

use crate::{
    BladeMotion, BurstCondition, Look, PressDirection, SCHEMA_VERSION, SpawnRule, SqueezeEffect,
    Timbre, limits,
};

/// Identifies one setting, for example to highlight it in the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    SchemaVersion,
    AppVersion,
    Seed,
    Mode,
    BallMultiplier,
    InitialBalls,
    Goal,
    BurstCondition,
    MaxBalls,
    SpawnRule,
    BallRadius,
    Gravity,
    Bounce,
    MaxSpeed,
    MinImpactSpeed,
    BallCooldown,
    BladeMotion,
    PressDirection,
    BladeCount,
    BladeSpeed,
    BladeLength,
    BladeThickness,
    SqueezeDuration,
    SqueezeEffect,
    TimeLimit,
    Look,
    Texts,
    Title,
    Subtitle,
    CounterLabel,
    GoalReached,
    TimeUp,
    Sound,
    Timbre,
    Volume,
    HitVolume,
    MilestoneVolume,
    FinaleVolume,
}

/// What a field accepts. `Display` completes the sentence "“Hedef” ...".
pub(crate) enum Rule {
    SchemaVersion,
    Seed,
    Mode,
    /// A JSON object that holds other fields.
    Group,
    Count(RangeInclusive<u32>),
    /// Range and unit.
    Number(RangeInclusive<f32>, &'static str),
    Text,
    Choice(Vec<String>),
}

impl Field {
    pub const ALL: [Self; 38] = [
        Self::SchemaVersion,
        Self::AppVersion,
        Self::Seed,
        Self::Mode,
        Self::BallMultiplier,
        Self::InitialBalls,
        Self::Goal,
        Self::BurstCondition,
        Self::MaxBalls,
        Self::SpawnRule,
        Self::BallRadius,
        Self::Gravity,
        Self::Bounce,
        Self::MaxSpeed,
        Self::MinImpactSpeed,
        Self::BallCooldown,
        Self::BladeMotion,
        Self::PressDirection,
        Self::BladeCount,
        Self::BladeSpeed,
        Self::BladeLength,
        Self::BladeThickness,
        Self::SqueezeDuration,
        Self::SqueezeEffect,
        Self::TimeLimit,
        Self::Look,
        Self::Texts,
        Self::Title,
        Self::Subtitle,
        Self::CounterLabel,
        Self::GoalReached,
        Self::TimeUp,
        Self::Sound,
        Self::Timbre,
        Self::Volume,
        Self::HitVolume,
        Self::MilestoneVolume,
        Self::FinaleVolume,
    ];

    /// Place in the JSON text, for example `sound.volume`.
    pub fn path(self) -> &'static str {
        self.info().0
    }

    /// Turkish name shown to the user.
    pub fn label(self) -> &'static str {
        self.info().1
    }

    pub(crate) fn rule(self) -> Rule {
        self.info().2
    }

    fn info(self) -> (&'static str, &'static str, Rule) {
        use Rule::{Choice, Count, Group, Number, Text};
        match self {
            Self::SchemaVersion => ("schema_version", "Ayar biçimi sürümü", Rule::SchemaVersion),
            Self::AppVersion => ("app_version", "Uygulama sürümü", Text),
            Self::Seed => ("seed", "Seed", Rule::Seed),
            Self::Mode => ("mode", "Oyun modu", Rule::Mode),
            Self::BallMultiplier => ("mode.ball_multiplier", "Top Katlama", Group),
            Self::InitialBalls => (
                "mode.ball_multiplier.initial_balls",
                "Başlangıç topu",
                Count(limits::INITIAL_BALLS),
            ),
            Self::Goal => ("mode.ball_multiplier.goal", "Hedef", Count(limits::GOAL)),
            Self::BurstCondition => (
                "mode.ball_multiplier.burst_condition",
                "Patlama",
                Choice(json_names(&BurstCondition::ALL)),
            ),
            Self::MaxBalls => (
                "mode.ball_multiplier.max_balls",
                "En fazla top",
                Count(limits::MAX_BALLS),
            ),
            Self::SpawnRule => (
                "mode.ball_multiplier.spawn_rule",
                "Çoğalma kuralı",
                Choice(json_names(&SpawnRule::ALL)),
            ),
            Self::BallRadius => (
                "mode.ball_multiplier.ball_radius",
                "Top yarıçapı",
                Number(limits::BALL_RADIUS, "px"),
            ),
            Self::Gravity => (
                "mode.ball_multiplier.gravity",
                "Yerçekimi",
                Number(limits::GRAVITY, "px/s²"),
            ),
            Self::Bounce => (
                "mode.ball_multiplier.bounce",
                "Zıplama",
                Number(limits::BOUNCE, ""),
            ),
            Self::MaxSpeed => (
                "mode.ball_multiplier.max_speed",
                "En yüksek hız",
                Number(limits::MAX_SPEED, "px/s"),
            ),
            Self::MinImpactSpeed => (
                "mode.ball_multiplier.min_impact_speed",
                "Geçerli çarpma hızı",
                Number(limits::MIN_IMPACT_SPEED, "px/s"),
            ),
            Self::BallCooldown => (
                "mode.ball_multiplier.ball_cooldown",
                "Top bekleme süresi",
                Number(limits::BALL_COOLDOWN, "saniye"),
            ),
            Self::BladeMotion => (
                "mode.ball_multiplier.blade_motion",
                "Kol hareketi",
                Choice(json_names(&BladeMotion::ALL)),
            ),
            Self::PressDirection => (
                "mode.ball_multiplier.press_direction",
                "Pres yönü",
                Choice(json_names(&PressDirection::ALL)),
            ),
            Self::BladeCount => (
                "mode.ball_multiplier.blade_count",
                "Kol sayısı",
                Count(limits::BLADE_COUNT),
            ),
            Self::BladeSpeed => (
                "mode.ball_multiplier.blade_speed",
                "Kol dönüşü",
                Number(limits::BLADE_SPEED, "rad/s"),
            ),
            Self::BladeLength => (
                "mode.ball_multiplier.blade_length",
                "Kol uzunluğu",
                Number(limits::BLADE_LENGTH, "px"),
            ),
            Self::BladeThickness => (
                "mode.ball_multiplier.blade_thickness",
                "Kol kalınlığı",
                Number(limits::BLADE_THICKNESS, "px"),
            ),
            Self::SqueezeDuration => (
                "mode.ball_multiplier.squeeze_duration",
                "Sıkıştırma süresi",
                Number(limits::SQUEEZE_DURATION, "saniye"),
            ),
            Self::SqueezeEffect => (
                "mode.ball_multiplier.squeeze_effect",
                "Sıkışma etkisi",
                Choice(json_names(&SqueezeEffect::ALL)),
            ),
            Self::TimeLimit => (
                "mode.ball_multiplier.time_limit",
                "Süre sınırı",
                Number(limits::TIME_LIMIT, "saniye"),
            ),
            Self::Look => ("look", "Görünüm", Choice(json_names(&Look::ALL))),
            Self::Texts => ("texts", "Yazılar", Group),
            Self::Title => ("texts.title", "Üst başlık", Text),
            Self::Subtitle => ("texts.subtitle", "Alt başlık", Text),
            Self::CounterLabel => ("texts.counter_label", "Sayaç etiketi", Text),
            Self::GoalReached => ("texts.goal_reached", "Hedefe ulaşma yazısı", Text),
            Self::TimeUp => ("texts.time_up", "Süre bitti yazısı", Text),
            Self::Sound => ("sound", "Ses", Group),
            Self::Timbre => ("sound.timbre", "Tını", Choice(json_names(&Timbre::ALL))),
            Self::Volume => (
                "sound.volume",
                "Genel ses düzeyi",
                Number(limits::VOLUME, ""),
            ),
            Self::HitVolume => (
                "sound.hit_volume",
                "Çarpma sesleri",
                Number(limits::VOLUME, ""),
            ),
            Self::MilestoneVolume => (
                "sound.milestone_volume",
                "Hedefe yaklaşma sesleri",
                Number(limits::VOLUME, ""),
            ),
            Self::FinaleVolume => (
                "sound.finale_volume",
                "Final sesi",
                Number(limits::VOLUME, ""),
            ),
        }
    }
}

/// Names of the variants as they appear in the JSON text.
fn json_names(variants: &[impl Serialize]) -> Vec<String> {
    variants
        .iter()
        .filter_map(|variant| match serde_json::to_value(variant) {
            Ok(serde_json::Value::String(name)) => Some(name),
            _ => None,
        })
        .collect()
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SchemaVersion => write!(f, "{SCHEMA_VERSION} olmalı"),
            Self::Seed => write!(f, "0 ile {} arasında bir tam sayı olmalı", u64::MAX),
            Self::Mode => f.write_str("{\"ball_multiplier\": { ... }} biçiminde olmalı"),
            Self::Group => f.write_str("süslü parantez içinde yazılmış ayarlardan oluşmalı"),
            Self::Count(range) => write!(
                f,
                "{} ile {} arasında bir tam sayı olmalı",
                range.start(),
                range.end()
            ),
            Self::Number(range, unit) => {
                let (start, end) = (turkish(*range.start()), turkish(*range.end()));
                let space = if unit.is_empty() { "" } else { " " };
                write!(f, "{start} ile {end}{space}{unit} arasında bir sayı olmalı")
            }
            Self::Text => write!(
                f,
                "en fazla {} karakterlik bir metin olmalı",
                limits::TEXT_MAX_CHARS
            ),
            Self::Choice(names) => write!(f, "şunlardan biri olmalı: {}", names.join(", ")),
        }
    }
}

/// Number with a decimal comma.
pub(crate) fn turkish(value: f32) -> String {
    if value.is_nan() {
        "sayı değil".to_owned()
    } else if value.is_infinite() {
        "sonsuz".to_owned()
    } else {
        value.to_string().replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::ProjectConfig;

    fn collect_paths(prefix: &str, value: &Value, paths: &mut Vec<String>) {
        for (key, value) in value.as_object().into_iter().flatten() {
            let path = format!("{prefix}{key}");
            collect_paths(&format!("{path}."), value, paths);
            paths.push(path);
        }
    }

    #[test]
    fn all_blade_settings_use_the_same_turkish_word() {
        for field in Field::ALL {
            if field.path().contains(".blade_") {
                assert!(field.label().starts_with("Kol "), "{}", field.label());
            }
        }
    }

    #[test]
    fn every_json_key_has_exactly_one_field() {
        let mut keys = Vec::new();
        let json = serde_json::to_value(ProjectConfig::default()).unwrap();
        collect_paths("", &json, &mut keys);
        let mut fields = Field::ALL.map(|field| field.path().to_owned()).to_vec();
        keys.sort();
        fields.sort();
        assert_eq!(keys, fields);
    }
}
