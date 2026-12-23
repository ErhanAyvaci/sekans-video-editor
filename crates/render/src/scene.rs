//! Turns a snapshot into the list of shapes that the graphics device draws.

use std::f32::consts::PI;

use bytemuck::{Pod, Zeroable};
use sekans_sim::{Ball, Snapshot};

use crate::{
    Effects, FRAME_HEIGHT, FRAME_WIDTH,
    effects::{Spark, Tint},
    finale,
    machine::{Machine, Piece},
    style::{BALL_COLORS, Material, Shadow, Style, TINTS},
};

/// Shutter time that stretches a moving particle into a streak, in seconds.
const STREAK_SECONDS: f32 = 0.014;
/// Shapes of a larger half width glow less per area, because their own light would wash them out.
const FULL_GLOW_WIDTH: f32 = 13.0;
const MAX_STREAK: f32 = 22.0;
/// Ball radius at which particles have their nominal size.
const SPARK_BALL_RADIUS: f32 = 18.0;

/// One shape; must match `Shape` in `scene.wgsl`. What the sizes mean depends on `kind`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Shape {
    pub(crate) center: [f32; 2],
    pub(crate) radius: f32,
    pub(crate) half_width: f32,
    /// Direction of the shape.
    pub(crate) angle: f32,
    /// Blur of the outline in pixels, 0 for a sharp one.
    pub(crate) blur: f32,
    pub(crate) opacity: f32,
    /// Scales the light given off to the bloom.
    pub(crate) glow: f32,
    /// 0 is cold, 1 shows the material `hot` instead.
    pub(crate) heat: f32,
    pub(crate) details: [f32; 3],
    /// First piece and number of pieces, for the kinds that are made of some.
    pub(crate) pieces: [u32; 2],
    pub(crate) kind: u32,
    pub(crate) material: u32,
    pub(crate) hot: u32,
}

/// A line of `half_width` on both sides of `radius`. A disc is a ring of radius 0.
const KIND_RING: u32 = 0;
/// Starts at its center and is `radius` long.
const KIND_CAPSULE: u32 = 1;
/// All of `pieces` as one shape: where several meet, no edge of one crosses another. `radius` is
/// how far they reach from the center.
pub(crate) const KIND_UNION: u32 = 2;
/// Ellipse that reaches `radius` in its direction and `half_width` across.
pub(crate) const KIND_ELLIPSE: u32 = 3;
/// Heavy body made of `pieces`. Its center is the middle of the plate that carries the face, its
/// direction is that of the plate, and the face is on the side of the negative second axis.
/// `half_width` belongs to the plate. Details: half length of the plate, place of the socket of the
/// piston along the plate, and half width of that socket. The material is a [`Surface`].
pub(crate) const KIND_BODY: u32 = 4;
/// Round rod with straight ends, `radius` long in both directions, that ends at the circle. The
/// first detail brightens it. The material is a [`Surface`].
pub(crate) const KIND_ROD: u32 = 5;
/// The part of a disc that is more than the first detail below its center. The material is a
/// [`Surface`].
pub(crate) const KIND_BASE: u32 = 6;

impl Shape {
    pub(crate) const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Uint32x2, 5 => Uint32x3
    ];

    pub(crate) fn disc(center: [f32; 2], radius: f32, material: u32) -> Self {
        Self {
            center,
            radius: 0.0,
            half_width: radius,
            angle: 0.0,
            blur: 0.0,
            opacity: 1.0,
            glow: (FULL_GLOW_WIDTH / radius).sqrt().min(1.0),
            heat: 0.0,
            details: [0.0; 3],
            pieces: [0; 2],
            kind: KIND_RING,
            material,
            hot: material,
        }
    }

    /// A line with round ends whose middle runs from one point to the other.
    pub(crate) fn capsule(from: [f32; 2], to: [f32; 2], half_width: f32, material: u32) -> Self {
        let [x, y] = minus(to, from);
        Self {
            radius: x.hypot(y) + half_width,
            angle: y.atan2(x),
            kind: KIND_CAPSULE,
            ..Self::disc(from, half_width, material)
        }
    }

    fn ball(ball: &Ball, radius: f32) -> Self {
        /// Squeezed balls keep some of their color.
        const MOST_LIT: f32 = 0.6;
        /// Pixels; a completely flat ball would be invisible.
        const THINNEST: f32 = 1.2;
        let material = BALLS + ball.generation % BALL_COLORS as u32;
        let disc = Self {
            heat: MOST_LIT * ball.glow.clamp(0.0, 1.0),
            hot: BALL_LIT,
            ..Self::disc(ball.center, radius * ball.scale, material)
        };
        if ball.squash <= 0.0 {
            return disc;
        }
        Self {
            radius: (disc.half_width * (1.0 - ball.squash)).max(THINNEST.min(disc.half_width)),
            half_width: disc.half_width * (1.0 + 0.5 * ball.squash),
            angle: ball.squash_direction,
            kind: KIND_ELLIPSE,
            ..disc
        }
    }

    fn shadow(self, shadow: &Shadow) -> Self {
        let scale = (self.half_width / Shadow::REFERENCE).clamp(0.2, 2.5);
        Self {
            center: [0, 1].map(|axis| self.center[axis] + shadow.offset[axis] * scale),
            // The shader tells the shadow of a rod by its blur.
            blur: (shadow.blur * scale).max(0.51),
            opacity: self.opacity * shadow.opacity,
            heat: 0.0,
            kind: match self.kind {
                KIND_BODY => KIND_UNION,
                kind => kind,
            },
            material: SHADOW,
            ..self
        }
    }
}

pub(crate) fn minus(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// Places in the material table of the shader.
const FLOOR: u32 = 0;
const SHADOW: u32 = 1;
const RING: u32 = 2;
pub(crate) const ARMS: u32 = 3;
pub(crate) const HUB: u32 = 4;
const SPARKS: u32 = 5;
pub(crate) const FACE: u32 = SPARKS + TINTS as u32;
pub(crate) const HOT_FACE: u32 = FACE + 1;
const BALL_LIT: u32 = HOT_FACE + 1;
const BALLS: u32 = BALL_LIT + 1;
pub(crate) const MATERIALS: usize = BALLS as usize + BALL_COLORS;

/// The materials of `style` in the order of the table.
pub(crate) fn materials(style: &Style) -> [Material; MATERIALS] {
    // Unused places repeat a material that exists; no shape refers to them.
    let floor = style.floor.unwrap_or(style.ring);
    let shadow = Material {
        core: style
            .shadow
            .as_ref()
            .map_or([0.0; 3], |s| s.color.to_linear()),
        body: style
            .shadow
            .as_ref()
            .map_or([0.0; 3], |s| s.color.to_linear()),
        core_edge: [0.0, 1.0],
        rim: 1.0,
        rim_from: 0.0,
        relief: 0.0,
        halo: [0.0; 3],
        finish: None,
    };
    let mut table = [floor; MATERIALS];
    table[SHADOW as usize] = shadow;
    table[RING as usize] = style.ring;
    table[ARMS as usize] = style.arms;
    table[HUB as usize] = style.hub;
    table[SPARKS as usize..FACE as usize].copy_from_slice(&style.sparks);
    table[FACE as usize] = style.machine.face;
    table[HOT_FACE as usize] = style.machine.hot_face;
    table[BALL_LIT as usize] = style.lit_ball;
    table[BALLS as usize..].copy_from_slice(&style.balls);
    table
}

/// What one frame looks like, from back to front. Kept only for its memory.
#[derive(Default)]
pub(crate) struct Scene {
    pub(crate) shapes: Vec<Shape>,
    pub(crate) pieces: Vec<Piece>,
    machine: Machine,
}

impl Scene {
    pub(crate) fn build(&mut self, snapshot: &Snapshot, effects: &Effects, style: &Style) {
        let Self {
            shapes,
            pieces,
            machine,
        } = self;
        shapes.clear();
        let arena = snapshot.arena;

        // The arena is what the finale makes vanish: everything but the balls and the particles.
        let opacity = finale::arena_opacity(snapshot.finale);
        machine.build(snapshot, style, pieces);
        let shown = |shape: &Shape| Shape { opacity, ..*shape };

        // Reaches under the ring so that no gap shows.
        let outer = arena.radius + style.ring_width / 2.0;
        let ring = Shape {
            radius: outer,
            ..Shape::disc(arena.center, style.ring_width / 2.0, RING)
        };
        let ball_glow = ball_glow(snapshot, style, opacity);
        let shape_of = |ball: &Ball| {
            let shape = Shape::ball(ball, snapshot.ball_radius);
            Shape {
                glow: shape.glow * ball_glow,
                ..shape
            }
        };
        let visible = snapshot.balls.iter().filter(|ball| ball.scale > 0.01);
        // Balloons are wider than the gap they are in, so whatever squeezes them covers the rest.
        let (balloons, balls) = (
            visible.clone().filter(|ball| is_balloon(ball)),
            visible.clone().filter(|ball| !is_balloon(ball)),
        );

        if style.floor.is_some() && opacity > 0.0 {
            shapes.push(shown(&Shape::disc(arena.center, outer, FLOOR)));
        }
        if let Some(shadow) = &style.shadow {
            // All shadows lie on the floor, below every solid shape.
            shapes.extend(visible.map(|ball| shape_of(ball).shadow(shadow)));
            if opacity > 0.0 {
                let solid = machine.behind.iter().chain([&ring]).chain(&machine.front);
                // Faces are part of a body that has a shadow already.
                let solid = solid.filter(|shape| shape.material != FACE);
                shapes.extend(solid.map(|shape| shown(shape).shadow(shadow)));
            }
        }
        if opacity > 0.0 {
            shapes.extend(machine.behind.iter().map(shown));
        }
        // Below everything solid: particles never hide balls and leave no scratches on the arms.
        // Their size follows that of the balls. Those that fall through the ring stay invisible
        // while it is there.
        let size = (snapshot.ball_radius / SPARK_BALL_RADIUS).clamp(0.5, 1.6);
        shapes.extend(effects.sparks(snapshot.sim_time).filter_map(|spark| {
            let [x, y] = minus(spark.position, arena.center);
            let visible = if x.hypot(y) > arena.radius {
                1.0 - opacity
            } else {
                1.0
            };
            (visible > 0.0).then(|| streak(&spark, size, style.spark_opacity * visible))
        }));
        shapes.extend(balloons.clone().map(shape_of));
        if opacity > 0.0 {
            let solid = machine.base.iter().chain([&ring]).chain(&machine.front);
            shapes.extend(solid.map(shown));
            let leaks = balloons.filter_map(|ball| machine.leak(ball, &shape_of(ball)));
            shapes.extend(leaks.map(|leak| Shape {
                opacity: opacity * leak.opacity,
                ..leak
            }));
        }
        shapes.extend(balls.map(shape_of));
    }
}

/// Whether a ball is swollen, or a full balloon that is bursting. Balls that grow out of the arms
/// are smaller than usual and dim from their first step on.
fn is_balloon(ball: &Ball) -> bool {
    ball.scale > 1.0 || (ball.squash == 0.0 && ball.glow >= 1.0)
}

/// Halos of many balls add up; dimming them keeps the arena from turning into one bright patch.
fn ball_glow(snapshot: &Snapshot, style: &Style, arena_opacity: f32) -> f32 {
    let Some(bloom) = &style.bloom else {
        return 0.0;
    };
    // Once the arena is gone, the balls have the whole frame to themselves.
    let arena = PI * snapshot.arena.radius * snapshot.arena.radius;
    let frame = (FRAME_WIDTH * FRAME_HEIGHT) as f32;
    let space = frame + (arena - frame) * arena_opacity;
    let ball = PI * snapshot.ball_radius * snapshot.ball_radius;
    let filled = snapshot.balls.len() as f32 * ball / space;
    1.0 / (1.0 + bloom.crowd_dimming * filled)
}

fn streak(spark: &Spark, size: f32, opacity: f32) -> Shape {
    let [x, y] = spark.position;
    let [vx, vy] = spark.velocity;
    let half_width = spark.size * size / 2.0;
    // Points backwards from the particle.
    let seconds = STREAK_SECONDS.min(MAX_STREAK / vx.hypot(vy).max(1.0));
    let tail = [x - vx * seconds, y - vy * seconds];
    let tint = match spark.tint {
        Tint::Wall => 0,
        Tint::Blade => 1,
        Tint::Ball => 2,
        Tint::Press => 3,
    };
    Shape {
        opacity: opacity * spark.strength,
        ..Shape::capsule(spark.position, tail, half_width, SPARKS + tint)
    }
}
