use std::f32::consts::TAU;

use crate::Arm;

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
    /// Set if the arms are the moving plates of a hydraulic press. Then [`arms`](Self::arms) has one
    /// plate with a table, and two without.
    pub press: Option<Press>,
    /// The arms and the hub once more, for turning arms only: `count` is 0 for other motions.
    /// Will be removed once everything draws [`arms`](Self::arms).
    pub blades: Blades,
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
        center: [540.0, 800.0],
        radius: 400.0,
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

/// State of a hydraulic press. Its plates have flat faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Press {
    /// How far it is closed: 0 is open, 1 means that the faces touch.
    pub closed: f32,
    /// Height in the video of the flat top of the table on which the plate comes down. The table
    /// is solid from there to the bottom of the circle and as wide as the circle. `None` if two
    /// plates move.
    pub table: Option<f32>,
}

/// Arms turning around the center of the arena, evenly spread, with round tips.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Blades {
    /// Number of arms, may be 0.
    pub count: u32,
    /// Direction of the first arm.
    pub angle: f32,
    /// From the center of the arena to the outermost point of the round tip.
    pub length: f32,
    /// Full width of an arm.
    pub thickness: f32,
    /// Radius of the disc in the middle. 0 means there is none.
    pub hub_radius: f32,
}

impl Blades {
    /// Direction of each arm.
    pub fn angles(self) -> impl Iterator<Item = f32> {
        (0..self.count).map(move |arm| self.angle + TAU * arm as f32 / self.count as f32)
    }
}

/// State of the finale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finale {
    /// Why the game ended.
    pub outcome: Outcome,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arms_are_spread_evenly() {
        let blades = Blades {
            count: 4,
            angle: 0.5,
            ..Blades::default()
        };
        let angles: Vec<f32> = blades.angles().collect();
        assert_eq!(angles.len(), 4);
        for (arm, angle) in angles.iter().enumerate() {
            assert!((angle - (0.5 + arm as f32 * TAU / 4.0)).abs() < 1e-6);
        }
        assert_eq!(Blades::default().angles().count(), 0);
    }
}
