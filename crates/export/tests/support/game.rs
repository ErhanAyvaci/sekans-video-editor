//! Settings of a short game.

use sekans_config::{
    ArmConfig, BallMultiplierConfig, BurstCondition, GameConfig, ProjectConfig, SpawnRule, styles,
};

/// Reaches its goal after a few seconds.
pub fn short_config() -> ProjectConfig {
    ProjectConfig {
        seed: 5,
        mode: GameConfig::BallMultiplier(BallMultiplierConfig {
            goal: 12,
            max_balls: 12,
            spawn_rule: SpawnRule::PlusThree,
            ball_cooldown: 0.25,
            burst_condition: BurstCondition::GoalReached,
            ball_radius: 20.0,
            arms: ArmConfig::new(styles::ALL[0], 20.0),
            ..Default::default()
        }),
        ..Default::default()
    }
}
