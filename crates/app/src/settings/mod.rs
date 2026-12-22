//! Everything about the settings that works without a window.

pub mod draft;
pub mod fit;
pub mod random;
pub mod session;
pub mod store;

use sekans_config::{
    BallMultiplierConfig, BladeMotion, Field, GameConfig, Look, ProjectConfig, SpawnRule,
    SqueezeEffect, Timbre,
};

/// The value behind one setting.
pub enum Slot<'a> {
    Seed(&'a mut u64),
    Count(&'a mut u32),
    Number(&'a mut f32),
    Text(&'a mut String),
    SpawnRule(&'a mut SpawnRule),
    BladeMotion(&'a mut BladeMotion),
    SqueezeEffect(&'a mut SqueezeEffect),
    Look(&'a mut Look),
    Timbre(&'a mut Timbre),
}

/// `None` for fields that only group others or that the application fills in itself.
pub fn slot(config: &mut ProjectConfig, field: Field) -> Option<Slot<'_>> {
    let GameConfig::BallMultiplier(ball) = &mut config.mode;
    let texts = &mut config.texts;
    Some(match field {
        Field::SchemaVersion
        | Field::AppVersion
        | Field::Mode
        | Field::BallMultiplier
        | Field::Texts
        | Field::Sound
        // Not on the panel yet.
        | Field::BurstCondition
        | Field::PressDirection => return None,
        Field::Seed => Slot::Seed(&mut config.seed),
        Field::InitialBalls => Slot::Count(&mut ball.initial_balls),
        Field::Goal => Slot::Count(&mut ball.goal),
        Field::MaxBalls => Slot::Count(&mut ball.max_balls),
        Field::SpawnRule => Slot::SpawnRule(&mut ball.spawn_rule),
        Field::BallRadius => Slot::Number(&mut ball.ball_radius),
        Field::Gravity => Slot::Number(&mut ball.gravity),
        Field::Bounce => Slot::Number(&mut ball.bounce),
        Field::MaxSpeed => Slot::Number(&mut ball.max_speed),
        Field::MinImpactSpeed => Slot::Number(&mut ball.min_impact_speed),
        Field::BallCooldown => Slot::Number(&mut ball.ball_cooldown),
        Field::BladeMotion => Slot::BladeMotion(&mut ball.blade_motion),
        Field::BladeCount => Slot::Count(&mut ball.blade_count),
        Field::BladeSpeed => Slot::Number(&mut ball.blade_speed),
        Field::BladeLength => Slot::Number(&mut ball.blade_length),
        Field::BladeThickness => Slot::Number(&mut ball.blade_thickness),
        Field::SqueezeDuration => Slot::Number(&mut ball.squeeze_duration),
        Field::SqueezeEffect => Slot::SqueezeEffect(&mut ball.squeeze_effect),
        Field::TimeLimit => Slot::Number(&mut ball.time_limit),
        Field::Look => Slot::Look(&mut config.look),
        Field::Title => Slot::Text(&mut texts.title),
        Field::Subtitle => Slot::Text(&mut texts.subtitle),
        Field::CounterLabel => Slot::Text(&mut texts.counter_label),
        Field::GoalReached => Slot::Text(&mut texts.goal_reached),
        Field::TimeUp => Slot::Text(&mut texts.time_up),
        Field::Timbre => Slot::Timbre(&mut config.sound.timbre),
        Field::Volume => Slot::Number(&mut config.sound.volume),
        Field::HitVolume => Slot::Number(&mut config.sound.hit_volume),
        Field::MilestoneVolume => Slot::Number(&mut config.sound.milestone_volume),
        Field::FinaleVolume => Slot::Number(&mut config.sound.finale_volume),
    })
}

pub fn ball(config: &ProjectConfig) -> &BallMultiplierConfig {
    let GameConfig::BallMultiplier(ball) = &config.mode;
    ball
}

pub fn ball_mut(config: &mut ProjectConfig) -> &mut BallMultiplierConfig {
    let GameConfig::BallMultiplier(ball) = &mut config.mode;
    ball
}
