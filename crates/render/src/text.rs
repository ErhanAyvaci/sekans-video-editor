//! Turns texts into placed glyphs: font, line breaking and size. Knows nothing about pixels on the
//! graphics device or about colors.

use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, CacheKey, CacheKeyFlags, Command, Family, FeatureTag, FontFeatures, FontSystem,
    LayoutGlyph, Metrics, Shaping, SwashCache, SwashImage, Weight, fontdb,
};

/// The only fonts in use, so every computer draws the same picture.
const FONTS: [&[u8]; 2] = [
    include_bytes!("../../../assets/fonts/poppins/Poppins-ExtraBold.ttf"),
    include_bytes!("../../../assets/fonts/poppins/Poppins-SemiBold.ttf"),
];
const FAMILY: &str = "Poppins";

/// Lines are shaped once at this font size and then scaled.
const SHAPING_SIZE: f32 = 100.0;
/// Everything below is relative to the font size.
const LINE_HEIGHT: f32 = 1.15;
/// Least space between the letters of two lines, for tails above accents. Leaves room for both
/// outlines.
const LINE_GAP: f32 = 0.12;
const CAP_HEIGHT: f32 = 0.7;
/// Width of the outline around the letters.
pub(crate) const OUTLINE: f32 = 0.045;
/// Space between the colon of the counter and its digits.
const COUNTER_GAP: f32 = 0.27;
/// Space between the widest digits.
const DIGIT_GAP: f32 = 0.045;

/// A split after one of these reads better, so it may be this much more uneven.
const PUNCTUATION: [char; 5] = [':', ',', '.', '!', '?'];
const PUNCTUATION_BONUS: f32 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Face {
    ExtraBold,
    SemiBold,
}

/// Edges in frame pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

impl Rect {
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn width(self) -> f32 {
        self.right - self.left
    }

    fn height(self) -> f32 {
        self.bottom - self.top
    }

    fn scaled(self, scale: f32) -> Self {
        Self {
            left: self.left * scale,
            top: self.top * scale,
            right: self.right * scale,
            bottom: self.bottom * scale,
        }
    }

    fn moved(self, x: f32, y: f32) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }
}

/// Where a text goes and how large it may get.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Slot {
    pub(crate) face: Face,
    /// Font size of texts that are short enough.
    pub(crate) size: f32,
    /// A text that would need a smaller size than this is split into two lines.
    pub(crate) readable: f32,
    /// Middle of the capital letters.
    pub(crate) middle: f32,
    /// Letters and outlines stay inside. The text is centered between left and right.
    pub(crate) bounds: Rect,
}

/// A glyph with its place: the pixel its image is relative to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placed {
    pub(crate) key: CacheKey,
    pub(crate) x: i32,
    pub(crate) y: i32,
}

/// A text that is ready to be drawn.
#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub(crate) glyphs: Vec<Placed>,
    pub(crate) font_size: f32,
    /// Box around letters and outlines, with all reserved digits.
    pub(crate) ink: Rect,
    /// Places for the digits of the counter, from left to right.
    cells: Vec<[f32; 2]>,
}

/// Fonts and everything that reads them.
pub(crate) struct Typesetter {
    fonts: FontSystem,
    rasterizer: SwashCache,
    /// At [`SHAPING_SIZE`], in the face of the counter.
    digits: Digits,
}

struct Digits {
    glyphs: [Line; 10],
    /// Every digit gets the width of the widest one.
    cell: f32,
}

/// One shaped line at [`SHAPING_SIZE`], starting at the origin.
#[derive(Debug, Clone)]
struct Line {
    glyphs: Vec<LayoutGlyph>,
    advance: f32,
    /// Without outlines.
    ink: Rect,
}

const COUNTER_FACE: Face = Face::ExtraBold;

impl Typesetter {
    pub(crate) fn new() -> Self {
        let mut database = fontdb::Database::new();
        for font in FONTS {
            database.load_font_source(fontdb::Source::Binary(Arc::new(font)));
        }
        // The locale only selects fallback fonts, and there are none.
        let mut typesetter = Self {
            fonts: FontSystem::new_with_locale_and_db("tr-TR".to_owned(), database),
            rasterizer: SwashCache::new(),
            digits: Digits {
                glyphs: std::array::from_fn(|_| Line::empty()),
                cell: 0.0,
            },
        };
        let glyphs = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
            .map(|digit| typesetter.shape(digit, COUNTER_FACE));
        let widest = glyphs.iter().map(|line| line.ink.width());
        let cell = widest.fold(0.0, f32::max) + DIGIT_GAP * SHAPING_SIZE;
        typesetter.digits = Digits { glyphs, cell };
        typesetter
    }

    /// The text as it can be drawn: on one line, without characters that the font lacks.
    pub(crate) fn drawable(&mut self, text: &str, face: Face) -> String {
        let text = one_line(text);
        let mut missing = Vec::new();
        for glyph in self.glyphs(&text, face) {
            if glyph.glyph_id != 0 {
                continue;
            }
            let cluster = glyph.start..glyph.end;
            let Some(font) = self.fonts.get_font(glyph.font_id, glyph.font_weight) else {
                missing.push(cluster);
                continue;
            };
            // Only one character of a cluster may be missing, such as an unusual accent.
            let known = font.as_swash().charmap();
            let before = missing.len();
            for (index, character) in text[cluster.clone()].char_indices() {
                if known.map(character) == 0 {
                    let start = cluster.start + index;
                    missing.push(start..start + character.len_utf8());
                }
            }
            if missing.len() == before {
                missing.push(cluster);
            }
        }
        if missing.is_empty() {
            return text;
        }
        let kept: String = text
            .char_indices()
            .filter(|(index, _)| !missing.iter().any(|range| range.contains(index)))
            .map(|(_, character)| character)
            .collect();
        one_line(&kept)
    }

    /// Places a text, which should be [`drawable`](Self::drawable). `None` if it is empty.
    pub(crate) fn layout(&mut self, text: &str, slot: &Slot) -> Option<Layout> {
        self.layout_with_digits(text, slot, 0)
    }

    /// Like `layout`, with a colon and room for `digits` digits after the text. The place of the
    /// text depends on the number of digits only, not on their values.
    pub(crate) fn layout_counter(
        &mut self,
        label: &str,
        slot: &Slot,
        digits: usize,
    ) -> Option<Layout> {
        if label.is_empty() {
            return None;
        }
        debug_assert_eq!(slot.face, COUNTER_FACE);
        self.layout_with_digits(&format!("{label}:"), slot, digits)
    }

    /// The glyphs of a number in the cells of a counter. Digits that need more cells than reserved
    /// continue to the right, so nothing else moves.
    pub(crate) fn counter_digits(&self, layout: &Layout, count: u32) -> Vec<Placed> {
        let scale = layout.font_size / SHAPING_SIZE;
        let Some((&first, &last)) = layout.cells.first().zip(layout.cells.last()) else {
            return Vec::new();
        };
        let mut placed = Vec::new();
        for (index, digit) in count.to_string().bytes().enumerate() {
            let line = &self.digits.glyphs[usize::from(digit - b'0')];
            let extra = (index + 1).saturating_sub(layout.cells.len()) as f32;
            let [x, y] = match layout.cells.get(index) {
                Some(&cell) => cell,
                None => [last[0] + extra * self.digits.cell * scale, first[1]],
            };
            let inset = (self.digits.cell - line.ink.width()) / 2.0 - line.ink.left;
            line.place(scale, x + inset * scale, y, &mut placed);
        }
        placed
    }

    /// Coverage of a glyph, 8 bits per pixel.
    pub(crate) fn rasterize(&mut self, key: CacheKey) -> Option<SwashImage> {
        self.rasterizer.get_image_uncached(&mut self.fonts, key)
    }

    fn layout_with_digits(&mut self, text: &str, slot: &Slot, digits: usize) -> Option<Layout> {
        if text.is_empty() {
            return None;
        }
        // Reserved width at the end of the last line.
        let tail = if digits == 0 {
            0.0
        } else {
            COUNTER_GAP * SHAPING_SIZE + digits as f32 * self.digits.cell
        };
        let single = vec![self.shape(text, slot.face)];
        let mut lines = single;
        let mut size = Block::new(&lines, tail).fitting_size(slot);
        if size < slot.readable
            && let Some(split) = self.split(text, slot, tail)
        {
            let split_size = Block::new(&split, tail).fitting_size(slot);
            if split_size > size {
                lines = split;
                size = split_size;
            }
        }
        Some(self.place(&lines, tail, digits, size, slot))
    }

    /// The best way to divide a text into two lines.
    fn split(&mut self, text: &str, slot: &Slot, tail: f32) -> Option<Vec<Line>> {
        let at_spaces: Vec<_> = text
            .match_indices(' ')
            .map(|(index, _)| (index, index + 1))
            .collect();
        let best = self.best_split(text, slot, tail, &at_spaces);
        // One enormous word: cutting it is better than unreadable letters.
        let middle = text.char_indices().nth(text.chars().count() / 2)?.0;
        let cut = self.best_split(text, slot, tail, &[(middle, middle)]);
        match (best, cut) {
            (Some(best), Some(cut)) => {
                let size = |lines| Block::new(lines, tail).fitting_size(slot);
                Some(if size(&best) < 0.6 * size(&cut) {
                    cut
                } else {
                    best
                })
            }
            (best, cut) => best.or(cut),
        }
    }

    /// `places`: where the first line ends and where the second one starts.
    fn best_split(
        &mut self,
        text: &str,
        slot: &Slot,
        tail: f32,
        places: &[(usize, usize)],
    ) -> Option<Vec<Line>> {
        let mut best: Option<(f32, Vec<Line>)> = None;
        for &(end, start) in places {
            let (first, second) = (&text[..end], &text[start..]);
            if first.is_empty() || second.is_empty() {
                continue;
            }
            let lines = vec![self.shape(first, slot.face), self.shape(second, slot.face)];
            let bonus = if first.ends_with(PUNCTUATION) {
                PUNCTUATION_BONUS
            } else {
                1.0
            };
            let width = Block::new(&lines, tail).widest * bonus;
            if best.as_ref().is_none_or(|&(least, _)| width < least) {
                best = Some((width, lines));
            }
        }
        best.map(|(_, lines)| lines)
    }

    fn place(
        &self,
        lines: &[Line],
        tail: f32,
        digits: usize,
        font_size: f32,
        slot: &Slot,
    ) -> Layout {
        let scale = font_size / SHAPING_SIZE;
        let outline = OUTLINE * font_size;
        let block = Block::new(lines, tail);
        let bounds = slot.bounds;
        let center = f32::midpoint(bounds.left, bounds.right);

        // Middle of the capitals of all lines, then moved so that accents stay inside.
        let below_first = (lines.len() - 1) as f32 * block.line_height * scale;
        let baseline = slot.middle + (CAP_HEIGHT * font_size - below_first) / 2.0;
        // A whole pixel is kept free on both sides because baselines are rounded.
        let highest = bounds.top + 1.0 + outline - block.top * scale;
        let lowest = bounds.bottom - 1.0 - outline - block.bottom * scale;
        let baseline = baseline.min(lowest).max(highest).round();

        let mut layout = Layout {
            glyphs: Vec::new(),
            font_size,
            ink: Rect {
                left: f32::INFINITY,
                top: f32::INFINITY,
                right: f32::NEG_INFINITY,
                bottom: f32::NEG_INFINITY,
            },
            cells: Vec::new(),
        };
        for (index, line) in lines.iter().enumerate() {
            let is_last = index + 1 == lines.len();
            let box_ = line.with_tail(if is_last { tail } else { 0.0 });
            let mut x = center - f32::midpoint(box_.left, box_.right) * scale;
            if digits > 2 {
                // Most of the time the last cell is still empty.
                let room = bounds.right - outline - (x + box_.right * scale);
                x += (self.digits.cell / 2.0 * scale).min(room.max(0.0));
            }
            let y = (baseline + index as f32 * block.line_height * scale).round();
            line.place(scale, x, y, &mut layout.glyphs);
            let ink = box_.scaled(scale).moved(x, y);
            layout.ink = layout.ink.union(Rect {
                left: ink.left - outline,
                top: ink.top - outline,
                right: ink.right + outline,
                bottom: ink.bottom + outline,
            });
            if is_last {
                let start = x + (line.advance + COUNTER_GAP * SHAPING_SIZE) * scale;
                layout.cells = (0..digits)
                    .map(|cell| [start + cell as f32 * self.digits.cell * scale, y])
                    .collect();
            }
        }
        layout
    }

    fn shape(&mut self, text: &str, face: Face) -> Line {
        let glyphs = self.glyphs(text, face);
        let advance = glyphs.iter().map(|glyph| glyph.x + glyph.w);
        let advance = advance.fold(0.0, f32::max);
        let mut ink: Option<Rect> = None;
        for glyph in &glyphs {
            let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
            let Some(outline) = self.rasterizer.get_outline_commands(&mut self.fonts, key) else {
                continue;
            };
            let x = glyph.x + glyph.x_offset * glyph.font_size;
            let y = glyph.y - glyph.y_offset * glyph.font_size;
            if let Some(shape) = bounds(outline) {
                let shape = shape.moved(x, y);
                ink = Some(ink.map_or(shape, |ink| ink.union(shape)));
            }
        }
        Line {
            glyphs,
            advance,
            ink: ink.unwrap_or(Rect {
                left: 0.0,
                top: -CAP_HEIGHT * SHAPING_SIZE,
                right: advance,
                bottom: 0.0,
            }),
        }
    }

    fn glyphs(&mut self, text: &str, face: Face) -> Vec<LayoutGlyph> {
        let weight = match face {
            Face::ExtraBold => Weight::EXTRA_BOLD,
            Face::SemiBold => Weight::SEMIBOLD,
        };
        // Ligatures would hide the difference between "fi" and "fı".
        let mut features = FontFeatures::new();
        features.disable(FeatureTag::STANDARD_LIGATURES);
        let attributes = Attrs::new()
            .family(Family::Name(FAMILY))
            .weight(weight)
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
            .font_features(features);
        let mut buffer = Buffer::new_empty(Metrics::relative(SHAPING_SIZE, LINE_HEIGHT));
        buffer.set_size(None, None);
        buffer.set_text(text, &attributes, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter().cloned())
            .collect()
    }
}

impl Line {
    fn empty() -> Self {
        Self {
            glyphs: Vec::new(),
            advance: 0.0,
            ink: Rect {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
        }
    }

    fn with_tail(&self, tail: f32) -> Rect {
        Rect {
            right: if tail > 0.0 {
                self.advance + tail
            } else {
                self.ink.right
            },
            ..self.ink
        }
    }

    fn place(&self, scale: f32, x: f32, y: f32, placed: &mut Vec<Placed>) {
        placed.extend(self.glyphs.iter().map(|glyph| {
            let physical = glyph.physical((x, y), scale);
            Placed {
                key: physical.cache_key,
                x: physical.x,
                y: physical.y,
            }
        }));
    }
}

/// Size of several lines at [`SHAPING_SIZE`], relative to the first baseline.
struct Block {
    /// Distance of the baselines.
    line_height: f32,
    widest: f32,
    top: f32,
    bottom: f32,
}

impl Block {
    fn new(lines: &[Line], tail: f32) -> Self {
        let needed = lines.windows(2).map(|pair| {
            let [upper, lower] = [&pair[0], &pair[1]];
            upper.ink.bottom - lower.ink.top + LINE_GAP * SHAPING_SIZE
        });
        let mut block = Self {
            line_height: needed.fold(LINE_HEIGHT * SHAPING_SIZE, f32::max),
            widest: 0.0,
            top: f32::INFINITY,
            bottom: f32::NEG_INFINITY,
        };
        for (index, line) in lines.iter().enumerate() {
            let is_last = index + 1 == lines.len();
            let ink = line.with_tail(if is_last { tail } else { 0.0 });
            let y = index as f32 * block.line_height;
            block.widest = block.widest.max(ink.width());
            block.top = block.top.min(ink.top + y);
            block.bottom = block.bottom.max(ink.bottom + y);
        }
        block
    }

    fn fitting_size(&self, slot: &Slot) -> f32 {
        // Two pixels are lost when baselines are rounded.
        let outline = 2.0 * OUTLINE;
        let width = slot.bounds.width() / (self.widest / SHAPING_SIZE + outline);
        let height =
            (slot.bounds.height() - 2.0) / ((self.bottom - self.top) / SHAPING_SIZE + outline);
        slot.size.min(width).min(height)
    }
}

/// Joins lines, removes invisible formatting characters and repeated spaces.
fn one_line(text: &str) -> String {
    let visible: String = text
        .chars()
        .filter(|character| {
            !matches!(character,
                '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
                | '\u{E0000}'..='\u{E0FFF}')
        })
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Box around an outline with y pointing down. Control points may make it a little too large.
fn bounds(outline: &[Command]) -> Option<Rect> {
    let mut found: Option<Rect> = None;
    let mut add = |x: f32, y: f32| {
        let point = Rect {
            left: x,
            top: -y,
            right: x,
            bottom: -y,
        };
        found = Some(found.map_or(point, |found| found.union(point)));
    };
    for command in outline {
        match command {
            Command::MoveTo(to) | Command::LineTo(to) => add(to.x, to.y),
            Command::QuadTo(control, to) => {
                add(control.x, control.y);
                add(to.x, to.y);
            }
            Command::CurveTo(first, second, to) => {
                add(first.x, first.y);
                add(second.x, second.y);
                add(to.x, to.y);
            }
            Command::Close => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: Slot = Slot {
        face: Face::ExtraBold,
        size: 72.0,
        readable: 46.0,
        middle: 240.0,
        bounds: Rect {
            left: 48.0,
            top: 202.0,
            right: 1032.0,
            bottom: 302.0,
        },
    };

    fn lines(layout: &Layout) -> usize {
        let mut baselines: Vec<i32> = layout.glyphs.iter().map(|glyph| glyph.y).collect();
        baselines.dedup();
        baselines.len()
    }

    #[test]
    fn every_turkish_letter_has_its_own_glyph() {
        let mut typesetter = Typesetter::new();
        for face in [Face::ExtraBold, Face::SemiBold] {
            let letters = "ğüşıöçİĞÜŞÖÇâîûÂÎÛgusiocIGUSOCaA";
            assert_eq!(typesetter.drawable(letters, face), letters);
            let mut glyphs: Vec<u16> = typesetter
                .glyphs(letters, face)
                .iter()
                .map(|glyph| glyph.glyph_id)
                .collect();
            assert_eq!(glyphs.len(), letters.chars().count());
            glyphs.sort_unstable();
            glyphs.dedup();
            assert_eq!(glyphs.len(), letters.chars().count(), "{face:?}");
            // A ligature would swallow the dot of the i.
            assert_eq!(typesetter.glyphs("fi", face).len(), 2);
        }
    }

    #[test]
    fn characters_without_a_glyph_disappear() {
        let mut typesetter = Typesetter::new();
        let mut drawable = |text| typesetter.drawable(text, Face::ExtraBold);
        assert_eq!(drawable("🎱 Top 👨‍👩‍👧 漢字 sayısı\n\t😀"), "Top sayısı");
        assert_eq!(drawable("🎱🎉"), "");
        assert_eq!(drawable(" \u{0} \u{200B} "), "");
        // Letters whose accents are separate characters, as some systems write them.
        let split_accents = "g\u{306}u\u{308}s\u{327}";
        assert_eq!(drawable(split_accents), split_accents);
        assert!(typesetter.layout("", &SLOT).is_none());
        assert!(typesetter.layout_counter("", &SLOT, 4).is_none());
    }

    #[test]
    fn long_texts_shrink_first_and_split_later() {
        let mut typesetter = Typesetter::new();
        let mut layout = |text: &str| typesetter.layout(text, &SLOT).unwrap();
        let short = layout("Kaç top olacak?");
        assert_eq!((lines(&short), short.font_size), (1, 72.0));
        let medium = layout("Bu çembere kaç top sığabilir acaba?");
        assert_eq!(lines(&medium), 1);
        assert!((46.0..72.0).contains(&medium.font_size));
        let long = layout("Bu kadar uzun bir başlık çemberin üstüne acaba sığabilir mi?");
        assert_eq!(lines(&long), 2);
        assert!(long.font_size > 36.0, "{}", long.font_size);
        // A single word can only be cut.
        let word = layout(&"m".repeat(60));
        assert_eq!(lines(&word), 2);
        assert!(word.font_size > 28.0, "{}", word.font_size);
    }

    #[test]
    fn letters_stay_inside_their_bounds() {
        let mut typesetter = Typesetter::new();
        let texts = [
            "1000 topa ulaşabilir mi?".to_owned(),
            "ĞÜŞİÖÇ ğüşıöç".to_owned(),
            "ğ".repeat(60),
            "Ğ ".repeat(30),
            "W".repeat(60),
            "i".repeat(60),
            format!("A {}", "Ş".repeat(58)),
            ".".to_owned(),
            "W".repeat(500),
        ];
        for text in &texts {
            let mut layouts = vec![typesetter.layout(text, &SLOT).unwrap()];
            layouts.extend((1..=4).map(|n| typesetter.layout_counter(text, &SLOT, n).unwrap()));
            for layout in layouts {
                let (ink, bounds) = (layout.ink, SLOT.bounds);
                assert!(
                    ink.left >= bounds.left - 0.1
                        && ink.right <= bounds.right + 0.1
                        && ink.top >= bounds.top
                        && ink.bottom <= bounds.bottom,
                    "{text}: {ink:?}"
                );
            }
        }
    }

    #[test]
    fn lines_with_tails_and_accents_do_not_touch() {
        let mut typesetter = Typesetter::new();
        let upper = typesetter.shape("ğçş", Face::ExtraBold);
        let lower = typesetter.shape("ĞÜİ", Face::ExtraBold);
        let gap = -upper.ink.bottom + lower.ink.top;
        let distance = Block::new(&[upper, lower], 0.0).line_height;
        assert!(distance + gap >= 2.0 * OUTLINE * SHAPING_SIZE);
    }

    #[test]
    fn the_counter_label_does_not_move() {
        let mut typesetter = Typesetter::new();
        let layout = typesetter.layout_counter("Toplar", &SLOT, 4).unwrap();
        let mut places: Vec<Vec<Placed>> = Vec::new();
        for count in [9, 10, 99, 100, 999, 1000, 1111, 12_345] {
            let digits = typesetter.counter_digits(&layout, count);
            assert_eq!(digits.len(), count.to_string().len(), "{count}");
            assert!(digits.is_sorted_by(|a, b| a.x < b.x), "{count}");
            places.push(digits);
        }
        // Equal digits in equal places give equal glyphs: 99 starts like 9, 100 like 10.
        assert_eq!(places[2][0], places[0][0]);
        assert_eq!(places[3][..2], places[1][..]);
        assert_eq!(places[5][..3], places[3][..]);
        // The label ends before the first digit.
        let end = layout.glyphs.iter().map(|glyph| glyph.x).max().unwrap();
        assert!(places.iter().all(|digits| digits[0].x > end));
    }
}
