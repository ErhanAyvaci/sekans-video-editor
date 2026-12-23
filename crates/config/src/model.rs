use sekans_styles::ArmConfig;
use serde::{Deserialize, Serialize};

use crate::{APP_VERSION, SCHEMA_VERSION};

/// Everything needed to produce one video.
///
/// The fields can be set freely; [`validate`](Self::validate) tells whether the result is usable.
/// Read it with [`from_json`](Self::from_json) only: Serde alone does not know the arms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectConfig {
    /// Layout of the JSON text, always [`SCHEMA_VERSION`] in a valid config.
    pub schema_version: u32,
    /// Application version that wrote the config. Reading keeps the stored value, so whoever
    /// produces a new video has to set it to [`APP_VERSION`].
    pub app_version: String,
    /// Same version, config and seed give the same video.
    pub seed: u64,
    pub mode: GameConfig,
    /// Changes only how the video is drawn, never what happens in it.
    pub look: Look,
    pub texts: TextConfig,
    pub sound: SoundConfig,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            app_version: APP_VERSION.to_owned(),
            seed: 1,
            mode: GameConfig::default(),
            look: Look::Neon,
            texts: TextConfig::default(),
            sound: SoundConfig::default(),
        }
    }
}

/// The game and its own settings. Each new game adds a variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameConfig {
    /// "Top Katlama": balls multiply when they hit the outer circle.
    BallMultiplier(BallMultiplierConfig),
}

impl Default for GameConfig {
    fn default() -> Self {
        Self::BallMultiplier(BallMultiplierConfig::default())
    }
}

/// Settings of "Top Katlama". The allowed ranges are in [`limits`](crate::limits).
///
/// Settings of the arms that change nothing at the moment are ignored: any finite value is valid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BallMultiplierConfig {
    pub initial_balls: u32,
    /// Ball count that starts the finale.
    pub goal: u32,
    /// What it takes for the balls to burst out of the circle in the finale.
    pub burst_condition: BurstCondition,
    /// The ball count never exceeds this. At most
    /// [`ball_capacity`](Self::ball_capacity).
    pub max_balls: u32,
    pub spawn_rule: SpawnRule,
    /// Radius of every ball during the whole run, in pixels.
    pub ball_radius: f32,
    /// Pixels per second squared.
    pub gravity: f32,
    /// Share of the speed kept after a bounce.
    pub bounce: f32,
    /// Pixels per second.
    pub max_speed: f32,
    /// Speed towards the wall from which a hit counts, in pixels per second.
    pub min_impact_speed: f32,
    /// Seconds until the same ball can multiply again.
    pub ball_cooldown: f32,
    /// Style of the arms and its own settings.
    #[serde(skip_deserializing, serialize_with = "crate::json::write_arms")]
    pub arms: ArmConfig,
    /// How squeezed balls are shown. Only for styles that [squeeze](sekans_styles::Style::squeezes).
    pub squeeze_effect: SqueezeEffect,
    /// Seconds until the game ends without reaching the goal.
    pub time_limit: f32,
}

impl Default for BallMultiplierConfig {
    fn default() -> Self {
        /// With this size, 1000 balls fill the circle and still fit beside the arms of every style.
        const BALL_RADIUS: f32 = 10.5;
        Self {
            initial_balls: 1,
            goal: 1000,
            burst_condition: BurstCondition::CircleFull,
            max_balls: 1000,
            spawn_rule: SpawnRule::PlusOne,
            ball_radius: BALL_RADIUS,
            gravity: 900.0,
            bounce: 0.9,
            max_speed: 1600.0,
            min_impact_speed: 80.0,
            ball_cooldown: sekans_styles::ALL[0].ball_cooldown,
            arms: ArmConfig::new(sekans_styles::ALL[0], BALL_RADIUS),
            squeeze_effect: SqueezeEffect::Squash,
            time_limit: 50.0,
        }
    }
}

/// When the finale ends with a burst. Without one it is calm: everything stays where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BurstCondition {
    /// The balls fill the whole circle when their count reaches the goal, see
    /// [`full_from`](BallMultiplierConfig::full_from).
    CircleFull,
    /// The ball count reaches the goal.
    GoalReached,
}

impl BurstCondition {
    pub const ALL: [Self; 2] = [Self::CircleFull, Self::GoalReached];
}

/// What a valid hit on the outer circle adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpawnRule {
    PlusOne,
    PlusTwo,
    PlusThree,
    /// Doubles the total on screen, at most once per
    /// [`MIN_DOUBLE_COOLDOWN`](crate::limits::MIN_DOUBLE_COOLDOWN).
    DoubleTotal,
}

impl SpawnRule {
    pub const ALL: [Self; 4] = [
        Self::PlusOne,
        Self::PlusTwo,
        Self::PlusThree,
        Self::DoubleTotal,
    ];
}

/// What happens to a ball that is caught between two arms. The rules stay the same: it always
/// turns into three balls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SqueezeEffect {
    /// The ball is pressed flat, and grows out of the opening arms together with the new ones.
    Squash,
    /// The ball swells like a balloon and bursts into three.
    Swell,
}

impl SqueezeEffect {
    pub const ALL: [Self; 2] = [Self::Squash, Self::Swell];
}

/// Style in which every game is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// Glowing neon tubes.
    Neon,
    /// Clean flat colors without any glow.
    Normal,
    /// Glossy sweets on a pastel background.
    Candy,
    /// Clear marbles in calm dark water.
    Glass,
    /// Polished and brushed metal.
    Metal,
    /// An arcade machine of the eighties.
    Retro,
}

impl Look {
    pub const ALL: [Self; 6] = [
        Self::Neon,
        Self::Normal,
        Self::Candy,
        Self::Glass,
        Self::Metal,
        Self::Retro,
    ];
}

/// Texts drawn on the video. An empty text is not drawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextConfig {
    /// May contain [`COUNT_PLACEHOLDER`](crate::COUNT_PLACEHOLDER), which stands for the goal.
    pub title: String,
    /// May contain [`COUNT_PLACEHOLDER`](crate::COUNT_PLACEHOLDER), which stands for the goal.
    pub subtitle: String,
    /// Word before the ball count, without the colon.
    pub counter_label: String,
    /// Final text when the goal is reached. May contain
    /// [`COUNT_PLACEHOLDER`](crate::COUNT_PLACEHOLDER), which stands for the final ball count.
    pub goal_reached: String,
    /// Final text when the time runs out. May contain
    /// [`COUNT_PLACEHOLDER`](crate::COUNT_PLACEHOLDER), which stands for the final ball count.
    pub time_up: String,
}

impl Default for TextConfig {
    fn default() -> Self {
        Self {
            title: "{sayı} topa ulaşabilir mi?".to_owned(),
            subtitle: "Her çarpma yeni bir top ekler".to_owned(),
            counter_label: "Toplar".to_owned(),
            goal_reached: "{sayı} TOPA ULAŞTI!".to_owned(),
            time_up: "SÜRE BİTTİ: {sayı}".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SoundConfig {
    pub timbre: Timbre,
    /// Level of everything together: 0 is silent, 1 is the full level of the mix.
    pub volume: f32,
    /// Share of `volume` for hits on the circle, the arms and other balls.
    pub hit_volume: f32,
    /// Share of `volume` for the round numbers on the way to the goal.
    pub milestone_volume: f32,
    /// Share of `volume` for the finale.
    pub finale_volume: f32,
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            timbre: Timbre::NeonPluck,
            volume: 1.0,
            hit_volume: 1.0,
            milestone_volume: 1.0,
            finale_volume: 1.0,
        }
    }
}

/// Instrument that plays the hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timbre {
    Marimba,
    Glass,
    NeonPluck,
    Kalimba,
}

impl Timbre {
    pub const ALL: [Self; 4] = [Self::Marimba, Self::Glass, Self::NeonPluck, Self::Kalimba];
}
