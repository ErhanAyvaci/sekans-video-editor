use serde::{Deserialize, Serialize};

use crate::{APP_VERSION, SCHEMA_VERSION};

/// Everything needed to produce one video.
///
/// The fields can be set freely; [`validate`](Self::validate) tells whether the result is usable.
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
/// Settings that the chosen [`BladeMotion`] does not use are ignored: any finite value is valid.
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
    pub blade_motion: BladeMotion,
    /// Only for [`BladeMotion::Press`].
    pub press_direction: PressDirection,
    /// Number of arms starting at the center. Only for [`BladeMotion::Spin`]; the other motions
    /// always have two.
    pub blade_count: u32,
    /// Radians per second. Only for [`BladeMotion::Spin`].
    pub blade_speed: f32,
    /// Pixels. From the center to the outermost point of the tip, or from end to end for
    /// [`BladeMotion::Press`]. At most [`longest_blade`](Self::longest_blade).
    pub blade_length: f32,
    /// Pixels. At most [`thickest_blade`](Self::thickest_blade).
    pub blade_thickness: f32,
    /// Seconds between two moments at which the blades meet. Not for [`BladeMotion::Spin`].
    pub squeeze_duration: f32,
    /// How squeezed balls are shown. Not for [`BladeMotion::Spin`].
    pub squeeze_effect: SqueezeEffect,
    /// Seconds until the game ends without reaching the goal.
    pub time_limit: f32,
}

impl Default for BallMultiplierConfig {
    fn default() -> Self {
        Self {
            initial_balls: 1,
            goal: 1000,
            burst_condition: BurstCondition::CircleFull,
            max_balls: 1000,
            spawn_rule: SpawnRule::PlusOne,
            ball_radius: 9.0,
            gravity: 900.0,
            bounce: 0.9,
            max_speed: 1600.0,
            min_impact_speed: 80.0,
            ball_cooldown: 0.25,
            blade_motion: BladeMotion::Spin,
            press_direction: PressDirection::FromTop,
            blade_count: 6,
            blade_speed: 0.8,
            blade_length: 360.0,
            blade_thickness: 16.0,
            squeeze_duration: 2.0,
            squeeze_effect: SqueezeEffect::Squash,
            time_limit: 45.0,
        }
    }
}

/// When the finale ends with a burst. Without one it is calm: everything stays where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BurstCondition {
    /// The balls fill the whole circle.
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

/// How the blades move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BladeMotion {
    /// The blades turn around the center.
    Spin,
    /// Two blades starting at the center turn in opposite directions and pass each other at the
    /// bottom and at the top.
    Opposed,
    /// Two blades starting at the center close and open.
    Scissors,
    /// A hydraulic press: thick plates close, crush what is between them, and open again.
    Press,
}

impl BladeMotion {
    pub const ALL: [Self; 4] = [Self::Spin, Self::Opposed, Self::Scissors, Self::Press];
}

/// From where the plates of a press come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressDirection {
    /// One plate comes down on a table that never moves.
    FromTop,
    /// Two upright plates come from the left and right and meet in the middle.
    FromSides,
}

impl PressDirection {
    pub const ALL: [Self; 2] = [Self::FromTop, Self::FromSides];
}

/// What happens to a ball that is caught between two blades. The rules stay the same: it always
/// turns into three balls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SqueezeEffect {
    /// The ball is pressed flat, and grows out of the opening blades together with the new ones.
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
}

impl Look {
    pub const ALL: [Self; 2] = [Self::Neon, Self::Normal];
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
    /// Share of `volume` for hits on the circle, the blades and other balls.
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
