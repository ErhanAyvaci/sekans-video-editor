//! Everything that differs between looks: colors, materials and post-processing.
//!
//! A new look is one more function that returns a [`Style`], see [`themes`](crate::themes). The rest of the crate must not assume a dark background or
//! that anything glows.

use sekans_config::Look;

use crate::{TextStyle, color::Srgb, scene::materials, text::Face, themes};

/// Number of ball colors; the generation of a ball picks one.
pub(crate) const BALL_COLORS: usize = 4;
/// Number of particle colors, see [`Tint`](crate::effects::Tint).
pub(crate) const TINTS: usize = 4;

/// How one look draws the scene.
pub(crate) struct Style {
    pub(crate) background: Background,
    /// The disc inside the ring, or `None` to leave the background visible there.
    pub(crate) floor: Option<Material>,
    pub(crate) ring: Material,
    /// The ring starts at the arena radius and grows outwards by this many pixels.
    pub(crate) ring_width: f32,
    pub(crate) arms: Material,
    pub(crate) hub: Material,
    pub(crate) machine: Machine,
    pub(crate) balls: [Material; BALL_COLORS],
    /// What a ball turns into while it is squeezed.
    pub(crate) lit_ball: Material,
    pub(crate) sparks: [Material; TINTS],
    /// Opacity of a particle at birth.
    pub(crate) spark_opacity: f32,
    pub(crate) shadow: Option<Shadow>,
    pub(crate) bloom: Option<Bloom>,
    /// Linear light up to here is shown unchanged and anything brighter is compressed softly.
    /// 1 shows the exact colors and clips.
    pub(crate) shoulder: f32,
    /// Width of the noise that hides the steps of dark gradients, in steps of the 8-bit output.
    /// 1 is just enough for the frame itself and leaves plain colors exact; video encoders smooth
    /// such faint noise away, so gradients that must stay free of bands need more.
    pub(crate) grain: f32,
    pub(crate) screen: Screen,
    /// Light added at the height of the finale flash.
    pub(crate) flash: [f32; 3],
    pub(crate) title: Paint,
    pub(crate) subtitle: Paint,
    pub(crate) counter: Paint,
    pub(crate) result: Paint,
    pub(crate) bar: Bar,
}

/// Colors of one text. All of them are premultiplied linear light, see [`cover`] and [`shine`].
pub(crate) struct Paint {
    pub(crate) fill: [f32; 4],
    /// The letters turn from `fill` at their top into this at their foot.
    pub(crate) low: [f32; 4],
    /// A second outline below the letters, which makes them look like thick blocks.
    pub(crate) block: Option<BlockShadow>,
    /// Keeps the letters apart from whatever lies behind them.
    pub(crate) outline: [f32; 4],
    /// Soft light or shadow around the letters.
    pub(crate) halo: [f32; 4],
    /// How far the halo lies below the letters, relative to the font size.
    pub(crate) halo_drop: f32,
}

pub(crate) struct BlockShadow {
    pub(crate) color: [f32; 4],
    /// How far it reaches down, relative to the font size.
    pub(crate) drop: f32,
}

/// Colors of the progress bar, like those of [`Paint`].
pub(crate) struct Bar {
    pub(crate) edge: [f32; 4],
    pub(crate) track: [f32; 4],
    pub(crate) fill: [f32; 4],
    /// Lower end of the filled part.
    pub(crate) low: [f32; 4],
    /// The filled part consists of this many square cells, 0 for one round piece.
    pub(crate) cells: u32,
    /// Light around the filled part.
    pub(crate) glow: [f32; 4],
    /// Width of that light in pixels, 0 for none.
    pub(crate) glow_reach: f32,
}

/// A color that hides what lies behind it.
pub(crate) fn cover(color: Srgb, opacity: f32) -> [f32; 4] {
    let [r, g, b] = color.times(opacity);
    [r, g, b, opacity]
}

/// Light that is added to what lies behind it, after dimming that by `shade`.
pub(crate) fn shine(color: Srgb, power: f32, shade: f32) -> [f32; 4] {
    let [r, g, b] = color.times(power);
    [r, g, b, shade]
}

/// Look of a text of the editor.
pub(crate) struct TitleLook {
    pub(crate) face: Face,
    pub(crate) paint: Paint,
    pub(crate) back: Option<Back>,
}

/// The box behind a text of the editor.
pub(crate) struct Back {
    pub(crate) color: [f32; 4],
    /// Space between the capitals and the edge of the box, relative to the font size.
    pub(crate) padding: [f32; 2],
    /// Least space between any letter and the edge of the box, relative to the font size.
    pub(crate) gap: f32,
}

pub(crate) fn title_look(style: TextStyle, boxed: bool) -> TitleLook {
    const NOTHING: [f32; 4] = [0.0; 4];
    let white = cover(Srgb([255; 3]), 1.0);
    let bare = Paint {
        fill: white,
        low: white,
        block: None,
        outline: NOTHING,
        halo: NOTHING,
        halo_drop: 0.0,
    };
    let (face, mut paint) = match style {
        TextStyle::Neon => (Face::ExtraBold, Style::of(Look::Neon).title),
        TextStyle::Outlined => {
            let paint = Paint {
                outline: cover(NIGHT, 1.0),
                halo: cover(NIGHT, 0.6),
                halo_drop: 0.04,
                ..bare
            };
            (Face::ExtraBold, paint)
        }
        TextStyle::Plain => {
            let paint = Paint {
                halo: cover(NIGHT, 1.0),
                halo_drop: 0.03,
                ..bare
            };
            (Face::SemiBold, paint)
        }
    };
    let glows = style == TextStyle::Neon;
    if boxed && !glows {
        // A shadow would only smear the edge of the box.
        paint.halo = NOTHING;
    }
    // Light has to fade away inside the box.
    let (padding, gap) = if glows {
        ([0.75, 0.7], 0.5)
    } else {
        ([0.5, 0.44], 0.12)
    };
    let back = boxed.then(|| Back {
        color: cover(NIGHT, 0.86),
        padding,
        gap,
    });
    TitleLook { face, paint, back }
}

/// Gradient around the center of the arena.
pub(crate) struct Background {
    pub(crate) center: Srgb,
    pub(crate) middle: Srgb,
    pub(crate) edge: Srgb,
    /// Distance of the edge color in pixels.
    pub(crate) radius: f32,
    pub(crate) pattern: Pattern,
    /// Color of the pattern, and how much of it is seen.
    pub(crate) ink: Srgb,
    pub(crate) ink_strength: f32,
}

/// Drawn on the background. Must match the kinds of `pattern_at` in `scene.wgsl`.
#[derive(Clone, Copy)]
pub(crate) enum Pattern {
    None,
    /// This many rays from the middle of the arena.
    Rays(f32),
    /// Soft round lights, one in every square cell of this many pixels.
    Bubbles(f32),
    /// A brushed plate with a seam and rivets above and below.
    Plate {
        /// Pixels from the middle of the arena.
        seams: f32,
        rivet_gap: f32,
    },
    /// A floor of tiles that reaches to a horizon.
    Tiles {
        across: f32,
        /// Pixels below the middle of the arena.
        horizon: f32,
    },
}

impl Pattern {
    pub(crate) fn numbers(self) -> [f32; 4] {
        match self {
            Self::None => [0.0; 4],
            Self::Rays(count) => [1.0, count, 0.0, 0.0],
            Self::Bubbles(cell) => [2.0, cell, 0.0, 0.0],
            Self::Plate { seams, rivet_gap } => [3.0, seams, rivet_gap, 0.0],
            Self::Tiles { across, horizon } => [4.0, across, horizon, 0.0],
        }
    }
}

/// The screen that the finished picture seems to be shown on.
pub(crate) struct Screen {
    /// Side of the square blocks that the picture is made of, or 0 for full sharpness. Even, so
    /// that every block is the exact mean of what it covers.
    pub(crate) block: f32,
    /// How dark the lines between the rows are.
    pub(crate) lines: f32,
    /// Pixels from one dark line to the next. Several, because the finest lines flicker where a
    /// video is shown smaller, and encoders smear them.
    pub(crate) line_gap: f32,
}

impl Screen {
    pub(crate) const CLEAR: Self = Self {
        block: 0.0,
        lines: 0.0,
        line_gap: 1.0,
    };
}

/// Surface of a shape. "Depth" is 0 on the center line of the shape and 1 on its outline.
#[derive(Clone, Copy)]
pub(crate) struct Material {
    /// Linear light in the middle.
    pub(crate) core: [f32; 3],
    /// Depths between which the core turns into the body.
    pub(crate) core_edge: [f32; 2],
    pub(crate) body: [f32; 3],
    /// Brightness at the outline, relative to the body.
    pub(crate) rim: f32,
    /// Depth at which the rim starts.
    pub(crate) rim_from: f32,
    /// Strength of the shading by a light from above, 0 for a flat color.
    pub(crate) relief: f32,
    /// Light given off to the bloom; black if the material does not glow.
    pub(crate) halo: [f32; 3],
    /// More about materials that are polished, clear or printed.
    pub(crate) finish: Option<Finish>,
}

/// What light does on a surface beyond simple shading. Start from [`Finish::NONE`]. Lights are
/// linear and get added to the color.
#[derive(Clone, Copy)]
pub(crate) struct Finish {
    /// Small sharp reflection of the lamp.
    pub(crate) glint: Spot,
    /// Large soft one.
    pub(crate) sheen: Spot,
    /// Light that has gone through the shape and collects on the far side.
    pub(crate) bounce: [f32; 3],
    /// Depth at which the bounce starts.
    pub(crate) bounce_from: f32,
    /// Slanted stripes along the shape.
    pub(crate) stripe: Stripe,
    /// Color at the lower end of the shape, and how much of it is seen there.
    pub(crate) low: [f32; 3],
    pub(crate) low_share: f32,
    /// Opacity in the middle. The rim is always solid.
    pub(crate) opacity: f32,
    /// How clearly the horizon of the room is reflected.
    pub(crate) mirror: f32,
    /// Strength of the bright wedges on turned metal.
    pub(crate) sweep: f32,
    /// Strength of fine lines along the shape.
    pub(crate) brush: f32,
    /// 1 shades in three hard steps instead of smoothly.
    pub(crate) steps: f32,
}

/// A patch of light. The radius is relative to that of the shape.
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub(crate) light: [f32; 3],
    pub(crate) radius: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Stripe {
    pub(crate) color: [f32; 3],
    /// Pixels, 0 for no stripes.
    pub(crate) width: f32,
}

impl Finish {
    pub(crate) const NONE: Self = Self {
        glint: Spot::NONE,
        sheen: Spot::NONE,
        bounce: [0.0; 3],
        bounce_from: 0.0,
        stripe: Stripe::NONE,
        low: [0.0; 3],
        low_share: 0.0,
        opacity: 1.0,
        mirror: 0.0,
        sweep: 0.0,
        brush: 0.0,
        steps: 0.0,
    };
}

impl Spot {
    const NONE: Self = Self {
        light: [0.0; 3],
        radius: 0.0,
    };

    /// White light.
    pub(crate) const fn white(power: f32, radius: f32) -> Self {
        Self {
            light: [power; 3],
            radius,
        }
    }
}

impl Stripe {
    pub(crate) const NONE: Self = Self {
        color: [0.0; 3],
        width: 0.0,
    };
}

impl Material {
    pub(crate) const fn flat(body: [f32; 3]) -> Self {
        Self {
            core: body,
            core_edge: [0.0, 1.0],
            body,
            rim: 1.0,
            rim_from: 0.0,
            relief: 0.0,
            halo: [0.0; 3],
            finish: None,
        }
    }
}

/// Everything that is made of metal.
pub(crate) struct Machine {
    /// By [`BODY`], [`ROD`], [`HOUSING`] and [`BASE`].
    pub(crate) surfaces: [Surface; SURFACES],
    /// Glowing tube along the outline of a body.
    pub(crate) line: Line,
    /// The hardened plate that touches the balls, and what it turns into under full pressure.
    pub(crate) face: Material,
    pub(crate) hot_face: Material,
    /// Light that a hot face throws on the metal behind it.
    pub(crate) warmth: [f32; 3],
    /// How much brighter and darker the slanted edges are than the surface.
    pub(crate) bevel: f32,
    /// Strength of the fine lines that brushing has left.
    pub(crate) brush: f32,
    /// Strength of the scratches next to a face.
    pub(crate) wear: f32,
    /// Opacity of the bodies between their edges.
    pub(crate) opacity: f32,
    /// Stripes around the rods.
    pub(crate) stripe: Stripe,
}

/// Colors of a metal where most and least light falls on it, in linear light.
#[derive(Clone, Copy)]
pub(crate) struct Surface {
    pub(crate) light: [f32; 3],
    pub(crate) dark: [f32; 3],
}

pub(crate) const BODY: u32 = 0;
pub(crate) const ROD: u32 = 1;
pub(crate) const HOUSING: u32 = 2;
pub(crate) const BASE: u32 = 3;
pub(crate) const SURFACES: usize = 4;

pub(crate) struct Line {
    pub(crate) core: [f32; 3],
    pub(crate) body: [f32; 3],
    pub(crate) halo: [f32; 3],
    /// Pixels, 0 for no line. Thinner on thin bodies.
    pub(crate) half_width: f32,
}

impl Line {
    pub(crate) const NONE: Self = Self {
        core: [0.0; 3],
        body: [0.0; 3],
        halo: [0.0; 3],
        half_width: 0.0,
    };
}

/// Soft shadow that every solid shape throws on the floor.
pub(crate) struct Shadow {
    pub(crate) color: Srgb,
    pub(crate) opacity: f32,
    /// Offset and blur in pixels for a shape of half width [`Shadow::REFERENCE`]. They grow and
    /// shrink with the shape.
    pub(crate) offset: [f32; 2],
    pub(crate) blur: f32,
}

impl Shadow {
    pub(crate) const REFERENCE: f32 = 18.0;
}

/// Glow around everything whose material has a halo.
pub(crate) struct Bloom {
    pub(crate) strength: f32,
    /// Weight of each blur level relative to the next smaller one. Higher reaches further.
    pub(crate) spread: f32,
    /// How much the balls dim their halos as they fill the arena.
    pub(crate) crowd_dimming: f32,
}

const BLUE: Srgb = Srgb([0x3D, 0x7B, 0xFF]);
const ORANGE: Srgb = Srgb([0xFF, 0x6A, 0x3D]);
const YELLOW: Srgb = Srgb([0xFF, 0xC5, 0x31]);
const RED: Srgb = Srgb([0xFF, 0x2D, 0x4A]);
const GREEN: Srgb = Srgb([0x35, 0xE0, 0xA1]);
const DARK: Srgb = Srgb([0x1B, 0x21, 0x30]);
pub(crate) const NIGHT: Srgb = Srgb([0x05, 0x07, 0x0D]);
const WHITE: Srgb = Srgb([0xF4, 0xF7, 0xFF]);

/// By generation.
const BALLS: [Srgb; BALL_COLORS] = [YELLOW, ORANGE, RED, GREEN];

impl Style {
    /// Whether anything needs the parts of the shader that only polished, clear, printed or
    /// patterned things use.
    pub(crate) fn has_finishes(&self) -> bool {
        materials(self)
            .iter()
            .any(|material| material.finish.is_some())
            || !matches!(self.background.pattern, Pattern::None)
            || self.machine.opacity < 1.0
            || self.machine.stripe.width > 0.0
    }

    pub(crate) fn of(look: Look) -> Self {
        match look {
            Look::Neon => neon(),
            Look::Normal => normal(),
            Look::Candy => themes::candy(),
            Look::Glass => themes::glass(),
            Look::Metal => themes::metal(),
            Look::Retro => themes::retro(),
        }
    }
}

/// Burning neon tubes in a dark room.
fn neon() -> Style {
    // Deeper than the brand colors, because the light around them makes them paler again.
    const DEEP_ORANGE: Srgb = Srgb([0xFF, 0x58, 0x1C]);
    const DEEP_RED: Srgb = Srgb([0xFF, 0x1C, 0x3C]);
    /// Glowing metal; its light has to stay orange on the blue of the room.
    const HOT: Srgb = Srgb([0xFF, 0x82, 0x0A]);
    const DEEP_BALLS: [Srgb; BALL_COLORS] = [YELLOW, DEEP_ORANGE, DEEP_RED, GREEN];

    let tube = |core: Srgb, core_power, body: Srgb, body_power, halo_power| Material {
        core: core.times(core_power),
        core_edge: [0.15, 0.7],
        body: body.times(body_power),
        rim: 0.45,
        rim_from: 0.7,
        relief: 0.0,
        halo: body.times(halo_power),
        finish: None,
    };
    // Sharp letters in front of their own light.
    let lit = |fill, light, power| Paint {
        fill: cover(fill, 1.0),
        low: cover(fill, 1.0),
        block: None,
        outline: cover(NIGHT, 0.85),
        halo: shine(light, power, 0.6),
        halo_drop: 0.0,
    };
    let spark = |color: Srgb| Material {
        halo: color.times(1.5),
        ..Material::flat(color.times(1.6))
    };
    let metal = |light, dark| Surface {
        light: Srgb(light).to_linear(),
        dark: Srgb(dark).to_linear(),
    };
    let arms = Material {
        core_edge: [0.0, 0.62],
        ..tube(Srgb([0xC4, 0xD8, 0xFF]), 1.3, BLUE, 1.2, 1.8)
    };
    Style {
        background: Background {
            center: Srgb([0x0B, 0x12, 0x28]),
            middle: Srgb([0x07, 0x0A, 0x16]),
            edge: Srgb([0x02, 0x03, 0x08]),
            radius: 1100.0,
            pattern: Pattern::None,
            ink: NIGHT,
            ink_strength: 0.0,
        },
        floor: None,
        ring: tube(
            Srgb([0xF4, 0xF8, 0xFF]),
            2.2,
            Srgb([0x5B, 0x8D, 0xFF]),
            1.3,
            2.4,
        ),
        ring_width: 14.0,
        arms,
        machine: Machine {
            surfaces: [
                metal([0x4A, 0x58, 0x7E], [0x18, 0x20, 0x36]),
                metal([0x6A, 0x82, 0xB8], [0x10, 0x17, 0x2A]),
                metal([0x34, 0x42, 0x66], [0x0C, 0x12, 0x20]),
                metal([0x3C, 0x4B, 0x72], [0x10, 0x16, 0x28]),
            ],
            line: Line {
                core: arms.core,
                body: arms.body,
                halo: arms.halo,
                half_width: 5.0,
            },
            face: tube(
                Srgb([0xD8, 0xE4, 0xFF]),
                0.9,
                Srgb([0x8F, 0xB2, 0xFF]),
                0.6,
                0.5,
            ),
            hot_face: tube(Srgb([0xFF, 0xC8, 0x78]), 1.7, HOT, 1.6, 2.2),
            warmth: HOT.times(0.45),
            bevel: 0.5,
            brush: 0.16,
            wear: 0.1,
            opacity: 1.0,
            stripe: Stripe::NONE,
        },
        hub: tube(
            Srgb([0xFF, 0xEE, 0xDC]),
            2.0,
            Srgb([0xFF, 0x62, 0x00]),
            1.1,
            1.8,
        ),
        balls: DEEP_BALLS.map(|color| {
            // The hot core keeps a trace of the color of its gas.
            let core = Srgb(color.0.map(|channel| 255 - (255 - channel) / 6));
            Material {
                core_edge: [0.08, 0.6],
                rim: 0.35,
                rim_from: 0.72,
                ..tube(core, 1.7, color, 0.85, 2.4)
            }
        }),
        // Hot rather than white, so that many of them do not dazzle.
        lit_ball: tube(
            Srgb([0xFF, 0xE6, 0xB4]),
            1.5,
            Srgb([0xFF, 0xD0, 0x90]),
            0.8,
            2.4,
        ),
        sparks: [
            spark(Srgb([0x9C, 0xBC, 0xFF])),
            spark(BLUE),
            spark(Srgb([0xFF, 0xD2, 0x6A])),
            spark(Srgb([0xFF, 0x9A, 0x3C])),
        ],
        spark_opacity: 0.7,
        shadow: None,
        bloom: Some(Bloom {
            strength: 0.28,
            spread: 0.8,
            crowd_dimming: 16.0,
        }),
        shoulder: 0.6,
        grain: 3.0,
        screen: Screen::CLEAR,
        flash: Srgb([0x86, 0xAE, 0xFF]).times(0.55),
        title: lit(Srgb([0xFF, 0xDF, 0x82]), YELLOW, 0.7),
        subtitle: lit(WHITE, BLUE, 0.6),
        counter: lit(WHITE, BLUE, 0.7),
        result: lit(Srgb([0xFF, 0xDF, 0x82]), DEEP_ORANGE, 0.7),
        bar: Bar {
            edge: cover(Srgb([0x2C, 0x3A, 0x66]), 1.0),
            track: cover(Srgb([0x10, 0x16, 0x2A]), 1.0),
            fill: cover(Srgb([0xFF, 0xDF, 0x82]), 1.0),
            low: cover(Srgb([0xFF, 0xDF, 0x82]), 1.0),
            cells: 0,
            glow: shine(YELLOW, 0.4, 0.0),
            glow_reach: 48.0,
        },
    }
}

/// Clean solid colors on a dark table, lit from above.
fn normal() -> Style {
    let solid = |color: Srgb, relief| Material {
        relief,
        ..Material::flat(color.to_linear())
    };
    let printed = |fill| Paint {
        fill: cover(fill, 1.0),
        low: cover(fill, 1.0),
        block: None,
        outline: cover(NIGHT, 0.9),
        halo: cover(NIGHT, 0.6),
        halo_drop: 0.05,
    };
    let metal = |light, dark| Surface {
        light: Srgb(light).to_linear(),
        dark: Srgb(dark).to_linear(),
    };
    Style {
        background: Background {
            center: DARK,
            middle: Srgb([0x17, 0x1C, 0x2A]),
            edge: Srgb([0x10, 0x14, 0x1E]),
            radius: 1100.0,
            pattern: Pattern::None,
            ink: NIGHT,
            ink_strength: 0.0,
        },
        floor: Some(solid(Srgb([0x28, 0x31, 0x47]), 0.0)),
        ring: solid(Srgb([0xEC, 0xF0, 0xF8]), 0.1),
        ring_width: 14.0,
        arms: solid(BLUE, 0.2),
        hub: solid(ORANGE, 0.2),
        machine: Machine {
            surfaces: [
                metal([0xC6, 0xCF, 0xDD], [0x72, 0x7E, 0x95]),
                metal([0x93, 0xA0, 0xB8], [0x3C, 0x47, 0x5E]),
                metal([0x6C, 0x79, 0x94], [0x36, 0x40, 0x56]),
                metal([0x9A, 0xA6, 0xBC], [0x40, 0x4A, 0x60]),
            ],
            line: Line::NONE,
            face: solid(Srgb([0xEC, 0xF0, 0xF8]), 0.15),
            hot_face: Material {
                core: Srgb([0xFF, 0xB0, 0x70]).to_linear(),
                core_edge: [0.0, 0.8],
                ..solid(ORANGE, 0.0)
            },
            warmth: Srgb([0xFF, 0x86, 0x3A]).times(0.3),
            bevel: 0.45,
            brush: 0.12,
            wear: 0.3,
            opacity: 1.0,
            stripe: Stripe::NONE,
        },
        balls: BALLS.map(|color| Material {
            // Separates touching balls of the same color.
            rim: 0.72,
            rim_from: 0.7,
            ..solid(color, 0.25)
        }),
        lit_ball: solid(WHITE, 0.1),
        sparks: [
            solid(Srgb([0xEC, 0xF0, 0xF8]), 0.0),
            solid(Srgb([0x8F, 0xB2, 0xFF]), 0.0),
            solid(Srgb([0xFF, 0xDD, 0x85]), 0.0),
            solid(Srgb([0xFF, 0xA6, 0x5C]), 0.0),
        ],
        spark_opacity: 0.65,
        shadow: Some(Shadow {
            color: Srgb([0x05, 0x07, 0x0D]),
            opacity: 0.45,
            offset: [0.0, 7.0],
            blur: 7.0,
        }),
        bloom: None,
        shoulder: 1.0,
        grain: 1.0,
        screen: Screen::CLEAR,
        flash: Srgb([0xB4, 0xC8, 0xFF]).times(0.3),
        title: printed(YELLOW),
        subtitle: printed(WHITE),
        counter: printed(WHITE),
        result: printed(YELLOW),
        bar: Bar {
            edge: cover(Srgb([0x4A, 0x58, 0x7C]), 1.0),
            track: cover(Srgb([0x28, 0x31, 0x47]), 1.0),
            fill: cover(YELLOW, 1.0),
            low: cover(YELLOW, 1.0),
            cells: 0,
            glow: [0.0; 4],
            glow_reach: 0.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_stand_out_from_their_outline_in_every_look() {
        let light = |[r, g, b, _]: [f32; 4]| 0.2126 * r + 0.7152 * g + 0.0722 * b;
        for look in Look::ALL {
            let style = Style::of(look);
            let paints = [&style.title, &style.subtitle, &style.counter, &style.result];
            for (index, paint) in paints.into_iter().enumerate() {
                for color in [paint.fill, paint.low] {
                    let [a, b] = [light(color), light(paint.outline)];
                    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    // What large letters need to be readable.
                    assert!(contrast >= 3.0, "{look:?}, text {index}: {contrast:.2}");
                }
            }
        }
    }
}
