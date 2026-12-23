//! The looks with a theme of their own: sweets, glass, metal and an old arcade machine.
//!
//! Every look is one function. It starts with its few named colors and derives the rest.

use crate::{
    color::Srgb,
    style::{
        BALL_COLORS, Background, Bar, BlockShadow, Finish, Line, Machine, Material, Paint, Pattern,
        Screen, Shadow, Spot, Stripe, Style, Surface, cover, shine,
    },
};

const WHITE: Srgb = Srgb([0xFF, 0xFF, 0xFF]);

fn solid(color: Srgb, relief: f32, finish: Finish) -> Material {
    Material {
        relief,
        finish: Some(finish),
        ..Material::flat(color.to_linear())
    }
}

fn flat(color: Srgb) -> Material {
    Material::flat(color.to_linear())
}

fn surface(light: Srgb, dark: Srgb) -> Surface {
    Surface {
        light: light.to_linear(),
        dark: dark.to_linear(),
    }
}

/// Shiny sweets and candy canes on a pastel background.
pub(crate) fn candy() -> Style {
    const CREAM: Srgb = Srgb([0xFF, 0xF8, 0xF0]);
    const PINK: Srgb = Srgb([0xFF, 0x5C, 0x93]);
    const DEEP_PINK: Srgb = Srgb([0xD8, 0x1F, 0x68]);
    const MINT: Srgb = Srgb([0x2E, 0xC2, 0xA2]);
    /// Outlines and shadows: dark enough to read on every pastel.
    const BERRY: Srgb = Srgb([0x6B, 0x1B, 0x55]);
    /// Strawberry, lemon, mint and blueberry.
    const BALLS: [Srgb; BALL_COLORS] = [
        Srgb([0xFF, 0x5F, 0x92]),
        Srgb([0xFF, 0xB9, 0x1F]),
        Srgb([0x2F, 0xC4, 0x9C]),
        Srgb([0x7C, 0x7D, 0xF5]),
    ];

    let sugar = Finish {
        glint: Spot::white(0.9, 0.24),
        sheen: Spot::white(0.32, 0.75),
        ..Finish::NONE
    };
    let cane = |color: Srgb, width| {
        let finish = Finish {
            sheen: Spot::white(0.12, 0.6),
            stripe: Stripe {
                color: color.to_linear(),
                width,
            },
            ..Finish::NONE
        };
        Material {
            rim: 0.72,
            rim_from: 0.55,
            ..solid(CREAM, 0.12, finish)
        }
    };
    let sticker = |fill, low| Paint {
        fill: cover(fill, 1.0),
        low: cover(low, 1.0),
        block: Some(BlockShadow {
            color: cover(BERRY, 1.0),
            drop: 0.055,
        }),
        outline: cover(BERRY, 1.0),
        halo: cover(BERRY, 0.25),
        halo_drop: 0.08,
    };
    Style {
        background: Background {
            center: Srgb([0xFF, 0xE3, 0xEC]),
            middle: Srgb([0xFB, 0xCF, 0xE0]),
            edge: Srgb([0xE6, 0xC3, 0xEE]),
            radius: 1100.0,
            pattern: Pattern::Rays(18.0),
            ink: Srgb([0xFF, 0xF1, 0xEA]),
            ink_strength: 0.55,
        },
        floor: Some(flat(Srgb([0xFF, 0xF6, 0xEE]))),
        ring: cane(PINK, 34.0),
        ring_width: 20.0,
        arms: cane(MINT, 17.0),
        hub: Material {
            rim: 0.75,
            rim_from: 0.6,
            ..solid(PINK, 0.15, sugar)
        },
        machine: Machine {
            surfaces: [
                surface(Srgb([0xFF, 0xC6, 0xDC]), Srgb([0xFF, 0x7E, 0xB2])),
                surface(WHITE, Srgb([0xE4, 0xC8, 0xDA])),
                surface(Srgb([0xB9, 0xF0, 0xE0]), Srgb([0x5C, 0xC4, 0xAC])),
                surface(Srgb([0xFF, 0xC6, 0xDC]), Srgb([0xFF, 0x7E, 0xB2])),
            ],
            line: Line::NONE,
            face: cane(PINK, 15.0),
            hot_face: Material {
                core: Srgb([0xFF, 0xD4, 0x5A]).to_linear(),
                core_edge: [0.0, 0.9],
                ..solid(Srgb([0xFF, 0x7A, 0x3C]), 0.0, Finish::NONE)
            },
            warmth: Srgb([0xFF, 0xA8, 0x4A]).times(0.3),
            bevel: 0.25,
            brush: 0.0,
            wear: 0.0,
            opacity: 1.0,
            stripe: Stripe {
                color: MINT.to_linear(),
                width: 15.0,
            },
        },
        balls: BALLS.map(|color| Material {
            rim: 0.62,
            rim_from: 0.68,
            ..solid(color, 0.18, sugar)
        }),
        lit_ball: solid(Srgb([0xFF, 0xF3, 0xB0]), 0.1, sugar),
        sparks: [
            PINK,
            MINT,
            Srgb([0xFF, 0xAE, 0x1A]),
            Srgb([0x7C, 0x7D, 0xF5]),
        ]
        .map(flat),
        spark_opacity: 0.9,
        shadow: Some(Shadow {
            color: BERRY,
            opacity: 0.26,
            offset: [0.0, 8.0],
            blur: 7.0,
        }),
        bloom: None,
        shoulder: 1.0,
        grain: 1.0,
        screen: Screen::CLEAR,
        flash: Srgb([0xFF, 0xE0, 0xA0]).times(0.12),
        title: Paint {
            outline: cover(WHITE, 1.0),
            ..sticker(Srgb([0xFF, 0x44, 0x85]), Srgb([0xB8, 0x12, 0x5C]))
        },
        subtitle: Paint {
            outline: cover(WHITE, 1.0),
            block: None,
            ..sticker(BERRY, BERRY)
        },
        counter: Paint {
            outline: cover(WHITE, 1.0),
            ..sticker(Srgb([0x9A, 0x2C, 0x7C]), BERRY)
        },
        result: sticker(Srgb([0xFF, 0xF0, 0x8A]), Srgb([0xFF, 0xA0, 0x3C])),
        bar: Bar {
            edge: cover(BERRY, 1.0),
            track: cover(WHITE, 1.0),
            fill: cover(Srgb([0xFF, 0x8F, 0xB8]), 1.0),
            low: cover(DEEP_PINK, 1.0),
            cells: 0,
            glow: [0.0; 4],
            glow_reach: 0.0,
        },
    }
}

/// Clear marbles in calm dark water.
pub(crate) fn glass() -> Style {
    const DEEP: Srgb = Srgb([0x02, 0x12, 0x1B]);
    const AQUA: Srgb = Srgb([0x6F, 0xE3, 0xE8]);
    const ICE: Srgb = Srgb([0xDC, 0xF7, 0xFA]);
    /// Aquamarine, amber, rose and emerald.
    const BALLS: [Srgb; BALL_COLORS] = [
        Srgb([0x3F, 0xC4, 0xFF]),
        Srgb([0xFF, 0xB0, 0x3C]),
        Srgb([0xFF, 0x6C, 0x9C]),
        Srgb([0x4C, 0xE8, 0x94]),
    ];

    let marble = |color: Srgb| Material {
        core: color.times(0.5),
        core_edge: [0.1, 0.8],
        rim: 1.35,
        rim_from: 0.68,
        ..solid(
            color,
            0.0,
            Finish {
                glint: Spot::white(1.0, 0.24),
                bounce: color.times(0.9),
                bounce_from: 0.1,
                opacity: 0.55,
                ..Finish::NONE
            },
        )
    };
    let frosted = |power: f32, opacity| Material {
        core: AQUA.times(0.16 * power),
        core_edge: [0.0, 0.9],
        body: AQUA.times(0.4 * power),
        rim: 2.4,
        rim_from: 0.66,
        ..solid(
            AQUA,
            0.25,
            Finish {
                glint: Spot {
                    light: ICE.times(0.55),
                    radius: 0.22,
                },
                bounce: AQUA.times(0.25),
                bounce_from: 0.3,
                opacity,
                brush: 0.12,
                ..Finish::NONE
            },
        )
    };
    let clear = |fill, low| Paint {
        fill: cover(fill, 1.0),
        low: cover(low, 1.0),
        block: None,
        outline: cover(DEEP, 0.92),
        halo: cover(DEEP, 0.75),
        halo_drop: 0.03,
    };
    Style {
        background: Background {
            center: Srgb([0x12, 0x4A, 0x58]),
            middle: Srgb([0x0A, 0x2E, 0x3D]),
            edge: Srgb([0x04, 0x16, 0x22]),
            radius: 1150.0,
            pattern: Pattern::Bubbles(330.0),
            ink: Srgb([0x4E, 0xB4, 0xBE]),
            ink_strength: 0.13,
        },
        floor: Some(solid(
            Srgb([0x07, 0x26, 0x33]),
            0.0,
            Finish {
                low: Srgb([0x0E, 0x40, 0x4C]).to_linear(),
                low_share: 1.0,
                opacity: 0.6,
                ..Finish::NONE
            },
        )),
        ring: frosted(1.3, 0.5),
        ring_width: 20.0,
        arms: frosted(1.15, 0.5),
        hub: marble(Srgb([0xFF, 0xB0, 0x3C])),
        machine: Machine {
            surfaces: [
                surface(Srgb([0xA8, 0xEC, 0xF0]), Srgb([0x2E, 0x84, 0x94])),
                surface(Srgb([0xC8, 0xF2, 0xF6]), Srgb([0x1C, 0x55, 0x66])),
                surface(Srgb([0x7C, 0xC4, 0xCE]), Srgb([0x1A, 0x4C, 0x5C])),
                surface(Srgb([0x7C, 0xC4, 0xCE]), Srgb([0x1E, 0x54, 0x64])),
            ],
            line: Line {
                core: ICE.times(0.9),
                body: AQUA.times(0.8),
                halo: [0.0; 3],
                half_width: 2.2,
            },
            face: frosted(1.8, 0.9),
            hot_face: Material {
                core: Srgb([0xFF, 0xE6, 0xB8]).to_linear(),
                core_edge: [0.0, 0.9],
                ..solid(Srgb([0xFF, 0x9C, 0x3C]), 0.0, Finish::NONE)
            },
            warmth: Srgb([0xFF, 0xA0, 0x50]).times(0.35),
            bevel: 0.3,
            brush: 0.05,
            wear: 0.0,
            opacity: 0.42,
            stripe: Stripe::NONE,
        },
        balls: BALLS.map(marble),
        lit_ball: Material {
            core: Srgb([0xFF, 0xF6, 0xE0]).times(0.9),
            ..marble(Srgb([0xFF, 0xE8, 0xC0]))
        },
        sparks: [
            ICE,
            AQUA,
            Srgb([0xFF, 0xD0, 0x8A]),
            Srgb([0xFF, 0xA8, 0x6A]),
        ]
        .map(flat),
        spark_opacity: 0.6,
        shadow: Some(Shadow {
            color: DEEP,
            opacity: 0.5,
            offset: [0.0, 9.0],
            blur: 9.0,
        }),
        bloom: None,
        shoulder: 1.0,
        grain: 3.0,
        screen: Screen::CLEAR,
        flash: Srgb([0x9C, 0xF0, 0xF0]).times(0.3),
        title: clear(WHITE, Srgb([0x8E, 0xE8, 0xEE])),
        subtitle: clear(ICE, ICE),
        counter: clear(WHITE, Srgb([0xB4, 0xEE, 0xF2])),
        result: clear(WHITE, Srgb([0x8E, 0xE8, 0xEE])),
        bar: Bar {
            edge: cover(Srgb([0x6C, 0xB8, 0xC2]), 1.0),
            track: cover(Srgb([0x0A, 0x2C, 0x3A]), 1.0),
            fill: cover(Srgb([0xD8, 0xFA, 0xFC]), 1.0),
            low: cover(Srgb([0x3C, 0xB6, 0xC4]), 1.0),
            cells: 0,
            glow: [0.0; 4],
            glow_reach: 0.0,
        },
    }
}

/// Polished balls between brushed arms in a workshop.
pub(crate) fn metal() -> Style {
    const COAL: Srgb = Srgb([0x0B, 0x0B, 0x0D]);
    const STEEL: Srgb = Srgb([0xC4, 0xC9, 0xD0]);
    const COPPER: Srgb = Srgb([0xE8, 0x7A, 0x40]);
    const GOLD: Srgb = Srgb([0xFF, 0xC4, 0x4E]);
    /// Gold, copper, chrome and blued steel.
    const BALLS: [Srgb; BALL_COLORS] = [GOLD, COPPER, STEEL, Srgb([0x5A, 0x90, 0xD8])];

    let polished = |color: Srgb| Material {
        rim: 0.45,
        rim_from: 0.74,
        ..solid(
            color,
            0.0,
            Finish {
                glint: Spot::white(0.7, 0.3),
                mirror: 1.0,
                ..Finish::NONE
            },
        )
    };
    let brushed = |color: Srgb, sweep| Material {
        rim: 0.4,
        rim_from: 0.66,
        ..solid(
            color,
            0.1,
            Finish {
                mirror: 0.75,
                brush: 0.25,
                sweep,
                ..Finish::NONE
            },
        )
    };
    let engraved = |fill, low| Paint {
        fill: cover(fill, 1.0),
        low: cover(low, 1.0),
        block: None,
        outline: cover(COAL, 1.0),
        halo: cover(COAL, 0.8),
        halo_drop: 0.05,
    };
    Style {
        background: Background {
            center: Srgb([0x36, 0x39, 0x3F]),
            middle: Srgb([0x2A, 0x2C, 0x31]),
            edge: Srgb([0x18, 0x19, 0x1D]),
            radius: 1150.0,
            pattern: Pattern::Plate {
                seams: 668.0,
                rivet_gap: 180.0,
            },
            ink: Srgb([0x92, 0x95, 0x9C]),
            ink_strength: 0.32,
        },
        floor: Some(solid(
            Srgb([0x2C, 0x2E, 0x33]),
            0.0,
            Finish {
                sweep: 0.9,
                ..Finish::NONE
            },
        )),
        ring: brushed(STEEL, 0.6),
        ring_width: 22.0,
        arms: brushed(Srgb([0xB4, 0xBA, 0xC4]), 0.0),
        hub: polished(COPPER),
        machine: Machine {
            surfaces: [
                surface(Srgb([0xB8, 0xBC, 0xC4]), Srgb([0x4C, 0x50, 0x58])),
                surface(Srgb([0xF4, 0xF6, 0xFA]), Srgb([0x2A, 0x2D, 0x33])),
                surface(Srgb([0xE8, 0x9A, 0x66]), Srgb([0x5A, 0x2C, 0x18])),
                surface(Srgb([0x96, 0x9A, 0xA2]), Srgb([0x34, 0x37, 0x3D])),
            ],
            line: Line::NONE,
            face: brushed(STEEL, 0.0),
            hot_face: Material {
                core: Srgb([0xFF, 0xE0, 0x90]).to_linear(),
                core_edge: [0.0, 0.9],
                ..solid(Srgb([0xFF, 0x70, 0x20]), 0.0, Finish::NONE)
            },
            warmth: Srgb([0xFF, 0x7C, 0x2C]).times(0.45),
            bevel: 0.6,
            brush: 0.35,
            wear: 0.35,
            opacity: 1.0,
            stripe: Stripe::NONE,
        },
        balls: BALLS.map(polished),
        lit_ball: Material {
            core: Srgb([0xFF, 0xE8, 0xB0]).to_linear(),
            core_edge: [0.0, 1.0],
            ..solid(Srgb([0xFF, 0x8A, 0x30]), 0.0, Finish::NONE)
        },
        sparks: [Srgb([0xFF, 0xE2, 0xA0]), STEEL, GOLD, COPPER].map(flat),
        spark_opacity: 0.85,
        shadow: Some(Shadow {
            color: COAL,
            opacity: 0.6,
            offset: [4.0, 8.0],
            blur: 6.0,
        }),
        bloom: None,
        shoulder: 1.0,
        grain: 2.5,
        screen: Screen::CLEAR,
        flash: Srgb([0xFF, 0xDC, 0xB4]).times(0.26),
        title: engraved(Srgb([0xFF, 0xF2, 0xC8]), Srgb([0xF2, 0xA0, 0x34])),
        subtitle: engraved(Srgb([0xE6, 0xE9, 0xEE]), Srgb([0xE6, 0xE9, 0xEE])),
        counter: engraved(WHITE, Srgb([0xA8, 0xAF, 0xBA])),
        result: engraved(Srgb([0xFF, 0xF2, 0xC8]), Srgb([0xF2, 0xA0, 0x34])),
        bar: Bar {
            edge: cover(Srgb([0x8A, 0x8F, 0x98]), 1.0),
            track: cover(Srgb([0x16, 0x17, 0x1A]), 1.0),
            fill: cover(Srgb([0xFF, 0xD0, 0x90]), 1.0),
            low: cover(Srgb([0xB8, 0x54, 0x20]), 1.0),
            cells: 0,
            glow: [0.0; 4],
            glow_reach: 0.0,
        },
    }
}

/// The screen of an arcade machine of the eighties.
pub(crate) fn retro() -> Style {
    const NIGHT: Srgb = Srgb([0x12, 0x06, 0x26]);
    const CYAN: Srgb = Srgb([0x2C, 0xE8, 0xF4]);
    const PALE_CYAN: Srgb = Srgb([0xA4, 0xF8, 0xFF]);
    const ORANGE: Srgb = Srgb([0xFF, 0x8A, 0x1E]);
    const MAGENTA: Srgb = Srgb([0xFF, 0x2E, 0x9A]);
    const YELLOW: Srgb = Srgb([0xFF, 0xE2, 0x4A]);
    const PURPLE: Srgb = Srgb([0x8A, 0x3C, 0xE8]);
    const BALLS: [Srgb; BALL_COLORS] = [CYAN, ORANGE, MAGENTA, YELLOW];

    let sprite = |color: Srgb| Material {
        rim: 0.12,
        rim_from: 0.72,
        halo: color.times(0.6),
        ..solid(
            color,
            0.35,
            Finish {
                glint: Spot::white(0.8, 0.34),
                steps: 1.0,
                ..Finish::NONE
            },
        )
    };
    let bar = |top: Srgb, low: Srgb| Material {
        halo: top.times(0.7),
        ..solid(
            top,
            0.4,
            Finish {
                low: low.to_linear(),
                low_share: 1.0,
                steps: 1.0,
                ..Finish::NONE
            },
        )
    };
    let blocks = |fill, low, shadow: Srgb| Paint {
        fill: cover(fill, 1.0),
        low: cover(low, 1.0),
        block: Some(BlockShadow {
            color: cover(shadow, 1.0),
            drop: 0.07,
        }),
        outline: cover(NIGHT, 1.0),
        halo: [0.0; 4],
        halo_drop: 0.0,
    };
    Style {
        background: Background {
            center: Srgb([0x2C, 0x10, 0x52]),
            middle: Srgb([0x20, 0x0B, 0x40]),
            edge: Srgb([0x12, 0x06, 0x26]),
            radius: 1150.0,
            pattern: Pattern::Tiles {
                across: 7.0,
                horizon: 120.0,
            },
            ink: MAGENTA,
            ink_strength: 0.45,
        },
        floor: Some(flat(Srgb([0x16, 0x08, 0x30]))),
        ring: bar(ORANGE, MAGENTA),
        ring_width: 20.0,
        arms: bar(PURPLE, PURPLE),
        hub: sprite(YELLOW),
        machine: Machine {
            surfaces: [
                surface(Srgb([0x8A, 0x3C, 0xE8]), Srgb([0x5A, 0x22, 0xA8])),
                surface(CYAN, Srgb([0x14, 0x5C, 0x9A])),
                surface(Srgb([0xFF, 0x8A, 0x1E]), Srgb([0xA8, 0x2C, 0x5A])),
                surface(Srgb([0x8A, 0x3C, 0xE8]), Srgb([0x4A, 0x1C, 0x90])),
            ],
            line: Line {
                core: CYAN.to_linear(),
                body: CYAN.to_linear(),
                halo: CYAN.times(0.5),
                half_width: 4.0,
            },
            face: bar(CYAN, CYAN),
            hot_face: Material {
                halo: YELLOW.times(0.8),
                ..solid(YELLOW, 0.0, Finish::NONE)
            },
            warmth: ORANGE.times(0.4),
            bevel: 0.5,
            brush: 0.0,
            wear: 0.0,
            opacity: 1.0,
            stripe: Stripe::NONE,
        },
        balls: BALLS.map(sprite),
        lit_ball: sprite(WHITE),
        sparks: [CYAN, PURPLE, YELLOW, ORANGE].map(|color| Material {
            halo: color.times(0.6),
            ..flat(color)
        }),
        spark_opacity: 1.0,
        shadow: Some(Shadow {
            color: Srgb([0x06, 0x02, 0x10]),
            opacity: 0.85,
            offset: [8.0, 8.0],
            blur: 0.0,
        }),
        bloom: Some(crate::style::Bloom {
            strength: 0.16,
            spread: 0.7,
            crowd_dimming: 16.0,
        }),
        shoulder: 0.9,
        grain: 2.0,
        screen: Screen {
            block: 4.0,
            lines: 0.14,
            line_gap: 8.0,
        },
        flash: Srgb([0xC0, 0x70, 0xFF]).times(0.35),
        title: blocks(YELLOW, ORANGE, MAGENTA),
        subtitle: blocks(PALE_CYAN, PALE_CYAN, Srgb([0x1C, 0x14, 0x66])),
        counter: blocks(WHITE, CYAN, PURPLE),
        result: blocks(YELLOW, ORANGE, MAGENTA),
        bar: Bar {
            edge: cover(MAGENTA, 1.0),
            track: cover(NIGHT, 1.0),
            fill: cover(YELLOW, 1.0),
            low: cover(ORANGE, 1.0),
            cells: 20,
            glow: shine(ORANGE, 0.0, 0.0),
            glow_reach: 0.0,
        },
    }
}
