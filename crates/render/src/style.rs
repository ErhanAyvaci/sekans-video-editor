//! Everything that differs between looks: colors, materials and post-processing.
//!
//! A new look is a new [`Style`] here. The rest of the crate must not assume a dark background or
//! that anything glows.

use sekans_config::Look;

use crate::color::Srgb;

/// Number of ball colors; the generation of a ball picks one.
pub(crate) const BALL_COLORS: usize = 4;
/// Number of particle colors, see [`Tint`](crate::effects::Tint).
pub(crate) const TINTS: usize = 3;

/// How one look draws the scene.
pub(crate) struct Style {
    pub(crate) background: Background,
    /// The disc inside the ring, or `None` to leave the background visible there.
    pub(crate) floor: Option<Material>,
    pub(crate) ring: Material,
    /// The ring starts at the arena radius and grows outwards by this many pixels.
    pub(crate) ring_width: f32,
    pub(crate) blades: Material,
    pub(crate) hub: Material,
    pub(crate) balls: [Material; BALL_COLORS],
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
    /// Keeps the letters apart from whatever lies behind them.
    pub(crate) outline: [f32; 4],
    /// Soft light or shadow around the letters.
    pub(crate) halo: [f32; 4],
    /// How far the halo lies below the letters, relative to the font size.
    pub(crate) halo_drop: f32,
}

/// Colors of the progress bar, like those of [`Paint`].
pub(crate) struct Bar {
    pub(crate) edge: [f32; 4],
    pub(crate) track: [f32; 4],
    pub(crate) fill: [f32; 4],
    /// Light around the filled part.
    pub(crate) glow: [f32; 4],
    /// Width of that light in pixels, 0 for none.
    pub(crate) glow_reach: f32,
}

/// A color that hides what lies behind it.
fn cover(color: Srgb, opacity: f32) -> [f32; 4] {
    let [r, g, b] = color.times(opacity);
    [r, g, b, opacity]
}

/// Light that is added to what lies behind it, after dimming that by `shade`.
fn shine(color: Srgb, power: f32, shade: f32) -> [f32; 4] {
    let [r, g, b] = color.times(power);
    [r, g, b, shade]
}

/// Gradient around the center of the arena.
pub(crate) struct Background {
    pub(crate) center: Srgb,
    pub(crate) middle: Srgb,
    pub(crate) edge: Srgb,
    /// Distance of the edge color in pixels.
    pub(crate) radius: f32,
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
}

impl Material {
    const fn flat(body: [f32; 3]) -> Self {
        Self {
            core: body,
            core_edge: [0.0, 1.0],
            body,
            rim: 1.0,
            rim_from: 0.0,
            relief: 0.0,
            halo: [0.0; 3],
        }
    }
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
const NIGHT: Srgb = Srgb([0x05, 0x07, 0x0D]);
const WHITE: Srgb = Srgb([0xF4, 0xF7, 0xFF]);

/// By generation.
const BALLS: [Srgb; BALL_COLORS] = [YELLOW, ORANGE, RED, GREEN];

impl Style {
    pub(crate) fn of(look: Look) -> Self {
        match look {
            Look::Neon => neon(),
            Look::Normal => normal(),
        }
    }
}

/// Burning neon tubes in a dark room.
fn neon() -> Style {
    // Deeper than the brand colors, because the light around them makes them paler again.
    const DEEP_ORANGE: Srgb = Srgb([0xFF, 0x58, 0x1C]);
    const DEEP_RED: Srgb = Srgb([0xFF, 0x1C, 0x3C]);
    const DEEP_BALLS: [Srgb; BALL_COLORS] = [YELLOW, DEEP_ORANGE, DEEP_RED, GREEN];

    let tube = |core: Srgb, core_power, body: Srgb, body_power, halo_power| Material {
        core: core.times(core_power),
        core_edge: [0.15, 0.7],
        body: body.times(body_power),
        rim: 0.45,
        rim_from: 0.7,
        relief: 0.0,
        halo: body.times(halo_power),
    };
    // Sharp letters in front of their own light.
    let lit = |fill, light, power| Paint {
        fill: cover(fill, 1.0),
        outline: cover(NIGHT, 0.85),
        halo: shine(light, power, 0.6),
        halo_drop: 0.0,
    };
    let spark = |color: Srgb| Material {
        halo: color.times(1.5),
        ..Material::flat(color.times(1.6))
    };
    Style {
        background: Background {
            center: Srgb([0x0B, 0x12, 0x28]),
            middle: Srgb([0x07, 0x0A, 0x16]),
            edge: Srgb([0x02, 0x03, 0x08]),
            radius: 1100.0,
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
        blades: Material {
            core_edge: [0.0, 0.62],
            ..tube(Srgb([0xC4, 0xD8, 0xFF]), 1.3, BLUE, 1.2, 1.8)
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
        sparks: [
            spark(Srgb([0x9C, 0xBC, 0xFF])),
            spark(BLUE),
            spark(Srgb([0xFF, 0xD2, 0x6A])),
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
        flash: Srgb([0x86, 0xAE, 0xFF]).times(0.55),
        title: lit(Srgb([0xFF, 0xDF, 0x82]), YELLOW, 0.7),
        subtitle: lit(WHITE, BLUE, 0.6),
        counter: lit(WHITE, BLUE, 0.7),
        result: lit(Srgb([0xFF, 0xDF, 0x82]), DEEP_ORANGE, 0.7),
        bar: Bar {
            edge: cover(Srgb([0x2C, 0x3A, 0x66]), 1.0),
            track: cover(Srgb([0x10, 0x16, 0x2A]), 1.0),
            fill: cover(Srgb([0xFF, 0xDF, 0x82]), 1.0),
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
        outline: cover(NIGHT, 0.9),
        halo: cover(NIGHT, 0.6),
        halo_drop: 0.05,
    };
    Style {
        background: Background {
            center: DARK,
            middle: Srgb([0x17, 0x1C, 0x2A]),
            edge: Srgb([0x10, 0x14, 0x1E]),
            radius: 1100.0,
        },
        floor: Some(solid(Srgb([0x28, 0x31, 0x47]), 0.0)),
        ring: solid(Srgb([0xEC, 0xF0, 0xF8]), 0.1),
        ring_width: 14.0,
        blades: solid(BLUE, 0.2),
        hub: solid(ORANGE, 0.2),
        balls: BALLS.map(|color| Material {
            // Separates touching balls of the same color.
            rim: 0.72,
            rim_from: 0.7,
            ..solid(color, 0.25)
        }),
        sparks: [
            solid(Srgb([0xEC, 0xF0, 0xF8]), 0.0),
            solid(Srgb([0x8F, 0xB2, 0xFF]), 0.0),
            solid(Srgb([0xFF, 0xDD, 0x85]), 0.0),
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
        flash: Srgb([0xB4, 0xC8, 0xFF]).times(0.3),
        title: printed(YELLOW),
        subtitle: printed(WHITE),
        counter: printed(WHITE),
        result: printed(YELLOW),
        bar: Bar {
            edge: cover(Srgb([0x4A, 0x58, 0x7C]), 1.0),
            track: cover(Srgb([0x28, 0x31, 0x47]), 1.0),
            fill: cover(YELLOW, 1.0),
            glow: [0.0; 4],
            glow_reach: 0.0,
        },
    }
}
