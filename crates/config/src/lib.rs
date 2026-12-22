//! Project settings, their validation and JSON storage.
//!
//! A [`ProjectConfig`] describes one video completely. This crate works on text only: reading and
//! writing files is up to the caller.

mod field;
mod json;
pub mod limits;
mod model;
mod validate;

pub use field::Field;
pub use json::ConfigError;
pub use model::{
    BallMultiplierConfig, BurstCondition, GameConfig, Look, ProjectConfig, SoundConfig, SpawnRule,
    SqueezeEffect, TextConfig, Timbre,
};
pub use sekans_styles::{self as styles, ArmConfig};
pub use validate::FieldError;

/// Version of the JSON layout written by this build. Older ones are read as well:
///
/// - 1: the arms were described by `blade_*`, `squeeze_duration` and `press_direction`.
/// - 2: they have their own object `arms`.
pub const SCHEMA_VERSION: u32 = 2;

/// Version of the application. All crates of the workspace share it.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stands for the goal in the title and subtitle, and for the final ball count in the final texts.
pub const COUNT_PLACEHOLDER: &str = "{sayı}";

/// Replaces every [`COUNT_PLACEHOLDER`] in a text.
pub fn fill_count(template: &str, count: u32) -> String {
    template.replace(COUNT_PLACEHOLDER, &count.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_title_follows_the_goal() {
        let title = TextConfig::default().title;
        let GameConfig::BallMultiplier(ball) = GameConfig::default();
        assert_eq!(fill_count(&title, ball.goal), "1000 topa ulaşabilir mi?");
        assert_eq!(fill_count(&title, 500), "500 topa ulaşabilir mi?");
    }

    #[test]
    fn the_count_enters_the_default_final_texts() {
        let texts = TextConfig::default();
        assert_eq!(fill_count(&texts.goal_reached, 1000), "1000 TOPA ULAŞTI!");
        assert_eq!(fill_count(&texts.time_up, 742), "SÜRE BİTTİ: 742");
        assert_eq!(fill_count("Bitti", 742), "Bitti");
    }
}
