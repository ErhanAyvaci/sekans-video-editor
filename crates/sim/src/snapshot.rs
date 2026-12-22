use sekans_styles::{Arm, CENTER, Part, RADIUS};

/// The moving part of one frame. Texts and the look come from the config, and the renderer makes
/// particles from the events.
///
/// Meant to be reused: filling it again keeps the memory of its lists.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    /// Number of physics steps done.
    pub tick: u64,
    /// Simulated seconds. Runs slower than the video in slow motion, so effects that move with
    /// the balls should follow it.
    pub sim_time: f64,
    /// The outer circle.
    pub arena: Arena,
    /// All balls have the same radius.
    pub ball_radius: f32,
    /// Later balls are drawn on top.
    pub balls: Vec<Ball>,
    /// The arms of every motion. They lie on top of each other at the hub.
    pub arms: Vec<Arm>,
    /// Radius of the disc in the middle of the arena. 0 means there is none.
    pub hub_radius: f32,
    /// The arms, the hub and everything else that belongs to them once more, but as what they are
    /// drawn as, from back to front. Balls are in front of a piston and its cylinder.
    pub parts: Vec<Part>,
    /// Number the counter shows. Keeps the result during the finale.
    pub count: u32,
    /// Count that ends the game, for the progress bar.
    pub goal: u32,
    /// Set from the first frame of the finale on.
    pub finale: Option<Finale>,
}

/// The outer circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arena {
    /// Center in video pixels.
    pub center: [f32; 2],
    /// Radius of the inner edge, which the balls touch. The line is drawn outside of it.
    pub radius: f32,
}

impl Arena {
    /// Place of the circle in the video.
    pub const STANDARD: Self = Self {
        center: CENTER,
        radius: RADIUS,
    };
}

impl Default for Arena {
    fn default() -> Self {
        Self::STANDARD
    }
}

/// One ball.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ball {
    /// Center in video pixels.
    pub center: [f32; 2],
    /// 0 for the first balls, otherwise one more than the ball that caused it. Selects the color.
    pub generation: u32,
    /// Drawn size compared to `ball_radius`: 1 is normal, 0 invisible. Larger while the ball
    /// swells, smaller while it grows out of the arms.
    pub scale: f32,
    /// How flat the ball is pressed, 0.0..=1.0. It is `1 - squash` times as thick as usual along
    /// `squash_direction`, and `1 + 0.5 * squash` times as wide across it.
    pub squash: f32,
    /// Angle of the direction in which the ball is pressed.
    pub squash_direction: f32,
    /// Extra light of a ball that is being squeezed or was just born from it, 0.0..=1.0.
    pub glow: f32,
}

impl Ball {
    /// A ball without any effect.
    pub fn new(center: [f32; 2], generation: u32) -> Self {
        Self {
            center,
            generation,
            scale: 1.0,
            squash: 0.0,
            squash_direction: 0.0,
            glow: 0.0,
        }
    }
}

/// State of the finale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finale {
    /// Why the game ended.
    pub outcome: Outcome,
    /// Whether the balls burst out of the circle, [`FINALE_BURST_AT`](crate::FINALE_BURST_AT) into
    /// the finale. Known from its first frame on. Otherwise the finale is calm: circle, arms and
    /// balls stay where they are, and slow motion lasts until the end.
    pub bursts: bool,
    /// Ball count for the result text.
    pub count: u32,
    /// Seconds of video time, not simulated time: 0 on the first frame of the finale, then
    /// 1/60 more per frame, also in slow motion.
    pub elapsed: f32,
}

/// Why the game ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The count reached the goal.
    GoalReached,
    /// The time limit passed first.
    TimeUp,
}
