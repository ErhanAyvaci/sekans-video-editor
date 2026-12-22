//! Texts of the editor: how they look, where their lines go and how they come and go.

use std::sync::Arc;

use crate::{
    FRAME_HEIGHT, FRAME_WIDTH,
    style::{TitleLook, title_look},
    text::{Placed, Rect, SMALLEST, Typesetter},
};

/// Texts keep this distance from all sides of the frame.
const MARGIN: f32 = 48.0;
const LARGEST: f32 = 400.0;
const BOX_RADIUS: f32 = 0.36;
/// Layouts kept for texts that are not in the current frame.
const REMEMBERED: usize = 64;

/// A text of one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Text<'a> {
    /// Long lines are broken, `\n` starts a new one. Characters that the font lacks are left out.
    pub text: &'a str,
    /// Middle of the text in frame pixels. A text that would leave the frame is moved inside.
    pub center: [f32; 2],
    /// Font size in pixels, from 12 to 400. Texts that would not fit get smaller.
    pub size: f32,
    pub style: TextStyle,
    /// Puts a dark, slightly transparent box behind the text.
    pub boxed: bool,
    pub enter: Animation,
    pub exit: Animation,
    /// Frames since the text appeared. Nothing is drawn from `length` on.
    pub frame: u32,
    /// Number of frames in which the text is visible.
    pub length: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextStyle {
    /// Glowing, like the title of the games.
    Neon,
    /// Bold and white with a dark outline; readable on everything.
    Outlined,
    /// White with nothing but a soft shadow.
    Plain,
}

impl TextStyle {
    pub const ALL: [Self; 3] = [Self::Neon, Self::Outlined, Self::Plain];
}

/// How a text comes or goes, and in how many frames. If both together take longer than the text
/// is visible, both get shorter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Animation {
    pub kind: AnimationKind,
    pub frames: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AnimationKind {
    #[default]
    None,
    Fade,
    /// Rises to its place, and sinks when it goes.
    Slide,
    /// Grows a little too large and settles.
    Pop,
}

/// Difference to the text at rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Motion {
    pub(crate) opacity: f32,
    pub(crate) scale: f32,
    /// Distance below the final place, relative to the font size.
    pub(crate) drop: f32,
}

const SLIDE_DISTANCE: f32 = 1.0;
const POP_FROM: f32 = 0.7;
const POP_TO: f32 = 0.85;
/// 1.7 would go beyond the final size by a tenth of the way.
const POP_OVERSHOOT: f32 = 2.2;
/// Texts that move are fully visible after this share of the way.
const MOVING_FADE: f32 = 0.6;

impl Motion {
    pub(crate) const STILL: Self = Self {
        opacity: 1.0,
        scale: 1.0,
        drop: 0.0,
    };

    /// `None` while the text is not visible. Depends on the frame number only.
    pub(crate) fn of(text: &Text) -> Option<Self> {
        if text.frame >= text.length {
            return None;
        }
        let frames = |animation: Animation| match animation.kind {
            AnimationKind::None => 0.0,
            _ => f64::from(animation.frames),
        };
        let (enter, exit) = (frames(text.enter), frames(text.exit));
        let length = f64::from(text.length);
        let fit = (length / (enter + exit)).min(1.0);
        // An animation of n frames shows n steps between "gone" and "there", without either end.
        let share = |frame: f64, frames: f64| ((frame / (frames * fit + 1.0)).min(1.0)) as f32;
        let entered = share(f64::from(text.frame) + 1.0, enter);
        let left = share(length - f64::from(text.frame), exit);
        let (enter, exit) = (
            Self::entering(text.enter.kind, entered),
            Self::leaving(text.exit.kind, left),
        );
        Some(Self {
            opacity: enter.opacity * exit.opacity,
            scale: enter.scale * exit.scale,
            drop: enter.drop + exit.drop,
        })
    }

    /// Fast at first and then slower and slower.
    fn entering(kind: AnimationKind, time: f32) -> Self {
        let eased = |time: f32| 1.0 - (1.0 - time).powi(3);
        let opacity = eased((time / MOVING_FADE).min(1.0));
        match kind {
            _ if time >= 1.0 => Self::STILL,
            AnimationKind::None => Self::STILL,
            AnimationKind::Fade => Self {
                opacity: eased(time),
                ..Self::STILL
            },
            AnimationKind::Slide => Self {
                opacity,
                drop: SLIDE_DISTANCE * (1.0 - eased(time)),
                ..Self::STILL
            },
            AnimationKind::Pop => {
                let left = 1.0 - time;
                let way = 1.0 + left * left * (POP_OVERSHOOT - (POP_OVERSHOOT + 1.0) * left);
                Self {
                    opacity,
                    scale: POP_FROM + (1.0 - POP_FROM) * way,
                    ..Self::STILL
                }
            }
        }
    }

    /// Starts and ends gently. `left` runs from 1 to 0.
    fn leaving(kind: AnimationKind, left: f32) -> Self {
        let shown = left * left * (3.0 - 2.0 * left);
        match kind {
            _ if left >= 1.0 => Self::STILL,
            AnimationKind::None => Self::STILL,
            AnimationKind::Fade => Self {
                opacity: shown,
                ..Self::STILL
            },
            AnimationKind::Slide => Self {
                opacity: shown,
                drop: SLIDE_DISTANCE * (1.0 - shown),
                ..Self::STILL
            },
            AnimationKind::Pop => Self {
                opacity: shown,
                scale: POP_TO + (1.0 - POP_TO) * shown,
                ..Self::STILL
            },
        }
    }
}

/// A text that is ready to be drawn, relative to its middle.
pub(crate) struct Title {
    pub(crate) glyphs: Vec<Placed>,
    pub(crate) font_size: f32,
    /// Around the letters with their outlines, or the box behind them.
    pub(crate) bounds: Rect,
    pub(crate) look: TitleLook,
}

impl Title {
    fn new(
        typesetter: &mut Typesetter,
        text: &str,
        size: f32,
        style: TextStyle,
        boxed: bool,
    ) -> Option<Self> {
        let look = title_look(style, boxed);
        let padding = look.back.as_ref().map_or([0.0; 2], |back| back.padding);
        let frame = [FRAME_WIDTH as f32, FRAME_HEIGHT as f32];
        let room = [0, 1].map(|axis| frame[axis] - 2.0 * (MARGIN + padding[axis] * size));
        let layout = typesetter.paragraph(text, look.face, size, room)?;

        let ink = layout.ink;
        let bounds = if let Some(back) = &look.back {
            let [x, y] = padding.map(|side| side * layout.font_size);
            let gap = back.gap * layout.font_size;
            let [top, bottom] = layout.capitals;
            Rect {
                left: (ink.left - x).floor(),
                top: (top - y).min(ink.top - gap).floor(),
                right: (ink.right + x).ceil(),
                bottom: (bottom + y).max(ink.bottom + gap).ceil(),
            }
        } else {
            ink
        };
        Some(Self {
            glyphs: layout.glyphs,
            font_size: layout.font_size,
            bounds,
            look,
        })
    }

    /// The whole pixel for the middle of the text: the wanted one, or the nearest at which nothing
    /// is cut off.
    pub(crate) fn place(&self, center: [f32; 2]) -> [f32; 2] {
        let Rect {
            left,
            top,
            right,
            bottom,
        } = self.bounds;
        let inside = |wanted: f32, before: f32, after: f32, side: u32| {
            let side = side as f32;
            let wanted = if wanted.is_nan() { side / 2.0 } else { wanted };
            let (least, most) = (MARGIN - before, side - MARGIN - after);
            wanted.min(most).max(least).round()
        };
        [
            inside(center[0], left, right, FRAME_WIDTH),
            inside(center[1], top, bottom, FRAME_HEIGHT),
        ]
    }

    pub(crate) fn corner_radius(&self) -> f32 {
        let Rect { top, bottom, .. } = self.bounds;
        (BOX_RADIUS * self.font_size).min((bottom - top) / 2.0)
    }
}

/// Lays texts out and remembers the results.
pub(crate) struct Titles {
    pub(crate) typesetter: Typesetter,
    /// Used last at the end.
    known: Vec<Known>,
}

struct Known {
    text: String,
    size: f32,
    style: TextStyle,
    boxed: bool,
    /// `None` if there is nothing to see.
    title: Option<Arc<Title>>,
}

impl Titles {
    pub(crate) fn new() -> Self {
        Self {
            typesetter: Typesetter::new(),
            known: Vec::new(),
        }
    }

    pub(crate) fn get(&mut self, text: &Text) -> Option<Arc<Title>> {
        if text.size.is_nan() {
            return None;
        }
        let (size, style, boxed) = (text.size.clamp(SMALLEST, LARGEST), text.style, text.boxed);
        let found = self.known.iter().position(|known| {
            known.size == size
                && known.style == style
                && known.boxed == boxed
                && known.text == text.text
        });
        let known = match found {
            Some(index) => self.known.remove(index),
            None => Known {
                text: text.text.to_owned(),
                size,
                style,
                boxed,
                title: Title::new(&mut self.typesetter, text.text, size, style, boxed)
                    .map(Arc::new),
            },
        };
        let title = known.title.clone();
        if self.known.len() == REMEMBERED {
            self.known.remove(0);
        }
        self.known.push(known);
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKS: [(TextStyle, bool); 6] = [
        (TextStyle::Neon, false),
        (TextStyle::Outlined, false),
        (TextStyle::Plain, false),
        (TextStyle::Neon, true),
        (TextStyle::Outlined, true),
        (TextStyle::Plain, true),
    ];

    fn text(text: &str) -> Text<'_> {
        Text {
            text,
            center: [540.0, 960.0],
            size: 72.0,
            style: TextStyle::Outlined,
            boxed: false,
            enter: Animation::default(),
            exit: Animation::default(),
            frame: 0,
            length: 60,
        }
    }

    fn lines(title: &Title) -> Vec<usize> {
        let mut rows: Vec<(i32, usize)> = Vec::new();
        for glyph in &title.glyphs {
            match rows.last_mut() {
                Some((y, count)) if *y == glyph.y => *count += 1,
                _ => rows.push((glyph.y, 1)),
            }
        }
        rows.into_iter().map(|(_, count)| count).collect()
    }

    fn motions(enter: Animation, exit: Animation, length: u32) -> Vec<Motion> {
        (0..length)
            .map(|frame| {
                Motion::of(&Text {
                    enter,
                    exit,
                    frame,
                    length,
                    ..text("")
                })
                .unwrap()
            })
            .collect()
    }

    fn animation(kind: AnimationKind, frames: u32) -> Animation {
        Animation { kind, frames }
    }

    #[test]
    fn lines_are_broken_evenly_and_line_breaks_are_kept() {
        let mut titles = Titles::new();
        let mut get = |content: &str| titles.get(&text(content)).unwrap();
        assert_eq!(lines(&get("Kaç top olacak?")), [15]);
        assert_eq!(get("Kaç top olacak?").font_size, 72.0);
        assert_eq!(lines(&get("Bir\niki\r\nüç")), [3, 3, 2]);
        // An empty line keeps its height, but not at the ends.
        let gap = get("\n\nBir\n\nüç\n🎱\n");
        assert_eq!(lines(&gap), [3, 2]);
        assert!(gap.bounds.bottom - gap.bounds.top > 3.0 * 72.0);

        let long = get("Bu çemberin içine kaç tane top sığabilir acaba, tahmin et bakalım");
        let counts = lines(&long);
        assert_eq!((counts.len(), long.font_size), (3, 72.0));
        let shortest = counts.iter().min().unwrap();
        assert!(counts.iter().max().unwrap() - shortest < 10, "{counts:?}");
    }

    #[test]
    fn everything_stays_inside_the_margins() {
        let mut titles = Titles::new();
        let texts = [
            "a".to_owned(),
            "ĞÜŞİÖÇ ğüşıöç\nĞÜŞİÖÇ".to_owned(),
            "W".repeat(300),
            "Çok uzun bir yazı ".repeat(400),
            "x\n".repeat(3000),
            "ş".repeat(50_000),
        ];
        for content in &texts {
            for (style, boxed) in LOOKS {
                for (size, center) in [
                    (1.0, [0.0, 0.0]),
                    (72.0, [5000.0, -20.0]),
                    (f32::INFINITY, [f32::NAN, f32::INFINITY]),
                ] {
                    let text = Text {
                        size,
                        style,
                        boxed,
                        center,
                        ..text(content)
                    };
                    let title = titles.get(&text).unwrap();
                    assert!(title.font_size > 11.0, "{}", title.font_size);
                    let [x, y] = title.place(center);
                    let bounds = title.bounds.moved(x, y);
                    let start: String = content.chars().take(10).collect();
                    assert!(
                        bounds.left >= MARGIN - 1.5
                            && bounds.top >= MARGIN - 1.5
                            && bounds.right <= FRAME_WIDTH as f32 - MARGIN + 1.5
                            && bounds.bottom <= FRAME_HEIGHT as f32 - MARGIN + 1.5,
                        "{start} {style:?} {boxed} {size}: {bounds:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_long_word_shrinks_and_an_endless_one_is_cut() {
        let mut titles = Titles::new();
        let mut get = |content: &str| titles.get(&text(content)).unwrap();
        let word = get("Muvaffakiyetsizleştiricileştir");
        assert_eq!(lines(&word).len(), 1);
        assert!((43.0..72.0).contains(&word.font_size));
        let endless = get(&"m".repeat(60));
        assert!(lines(&endless).len() > 3);
        assert_eq!(endless.font_size, 72.0);
        // Accents that are separate characters stay with their letters.
        let accents = get(&"g\u{306}".repeat(60));
        assert_eq!(accents.glyphs.len(), get(&"ğ".repeat(60)).glyphs.len());
    }

    #[test]
    fn nothing_to_draw_is_no_error() {
        let mut titles = Titles::new();
        for content in ["", " \n\t ", "🎱🎉", "👨‍👩‍👧\n🎱"] {
            assert!(titles.get(&text(content)).is_none());
        }
        let size = f32::NAN;
        assert!(titles.get(&Text { size, ..text("a") }).is_none());
    }

    #[test]
    fn texts_are_laid_out_only_once() {
        let mut titles = Titles::new();
        let first = titles.get(&text("Bir")).unwrap();
        let moved = Text {
            center: [1.0, 2.0],
            frame: 7,
            ..text("Bir")
        };
        assert!(Arc::ptr_eq(&first, &titles.get(&moved).unwrap()));
        let boxed = Text {
            boxed: true,
            ..text("Bir")
        };
        assert!(!Arc::ptr_eq(&first, &titles.get(&boxed).unwrap()));
        for number in 0..500 {
            titles.get(&text(&number.to_string()));
            titles.get(&text("Bir"));
        }
        assert_eq!(titles.known.len(), REMEMBERED);
        assert!(Arc::ptr_eq(&first, &titles.get(&text("Bir")).unwrap()));
    }

    #[test]
    fn animations_start_almost_invisible_and_end_at_rest() {
        for kind in [
            AnimationKind::Fade,
            AnimationKind::Slide,
            AnimationKind::Pop,
        ] {
            let frames = motions(animation(kind, 12), animation(kind, 8), 60);
            let opacity: Vec<f32> = frames.iter().map(|motion| motion.opacity).collect();
            assert!(opacity[0] > 0.0 && opacity[0] < 0.4, "{kind:?} {opacity:?}");
            assert!(opacity[59] > 0.0 && opacity[59] < 0.1, "{opacity:?}");
            assert!(opacity[..13].is_sorted() && opacity[52..].is_sorted_by(|a, b| a >= b));
            assert_ne!(frames[11], Motion::STILL);
            assert_eq!(frames[12..52], [Motion::STILL; 40]);
            assert_ne!(frames[52], Motion::STILL);
        }
        let slide = motions(
            animation(AnimationKind::Slide, 12),
            Animation::default(),
            30,
        );
        assert!(slide.is_sorted_by(|a, b| a.drop >= b.drop));
        let pop = motions(animation(AnimationKind::Pop, 20), Animation::default(), 30);
        let largest = pop.iter().map(|motion| motion.scale).fold(0.0, f32::max);
        assert!(pop[0].scale < 0.9);
        assert!((1.02..1.07).contains(&largest), "{largest}");
    }

    #[test]
    fn animations_that_are_too_long_share_the_time() {
        let fade = |frames| animation(AnimationKind::Fade, frames);
        assert_eq!(
            motions(fade(30), fade(10), 20),
            motions(fade(15), fade(5), 20)
        );
        for length in [1, 2, 3] {
            let frames = motions(fade(u32::MAX), fade(u32::MAX), length);
            assert!(frames.iter().all(|m| (0.1..=1.0).contains(&m.opacity)));
        }
        // Frames without a kind take no time.
        let none = animation(AnimationKind::None, 500);
        assert_eq!(motions(none, none, 5), [Motion::STILL; 5]);
        let gone = Text {
            frame: 60,
            ..text("a")
        };
        assert_eq!(Motion::of(&gone), None);
    }
}
