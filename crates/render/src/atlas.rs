//! Images of single glyphs, collected in one texture and drawn only once each.

use std::collections::HashMap;

use cosmic_text::{CacheKey, SwashContent, SwashImage};

use crate::text::{OUTLINE, Typesetter};

/// Holds the glyphs of all texts at once, even if every text is as long as allowed and no letter
/// repeats.
const SIZE: [u32; 2] = [2048, 4096];
/// The soft halo: spread relative to the font size, and share of its light. Strong light close to
/// the letters and a faint wide rest look like a glowing tube.
const HALO: [(f32, f32); 2] = [(0.08, 0.55), (0.25, 0.45)];
/// Width of outlines of tiny letters, in pixels.
const MIN_OUTLINE: f32 = 1.5;

/// Place of a glyph image in the texture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sprite {
    pub(crate) origin: [u32; 2],
    pub(crate) size: [u32; 2],
    /// From the pixel of the glyph to the upper left corner of the image.
    pub(crate) offset: [i32; 2],
}

/// The texture is full.
#[derive(Debug)]
pub(crate) struct Full;

pub(crate) struct Atlas {
    texture: wgpu::Texture,
    /// `None` for glyphs without an image, such as spaces.
    sprites: HashMap<CacheKey, Option<Sprite>>,
    shelves: Shelves,
}

impl Atlas {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self {
            texture: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glyphs"),
                size: wgpu::Extent3d {
                    width: SIZE[0],
                    height: SIZE[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }),
            sprites: HashMap::new(),
            shelves: Shelves::default(),
        }
    }

    pub(crate) fn view(&self) -> wgpu::TextureView {
        self.texture
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// The image of a glyph, drawn now if it is new. `None` if there is nothing to see.
    pub(crate) fn sprite(
        &mut self,
        queue: &wgpu::Queue,
        typesetter: &mut Typesetter,
        key: CacheKey,
    ) -> Result<Option<Sprite>, Full> {
        if let Some(&sprite) = self.sprites.get(&key) {
            return Ok(sprite);
        }
        let font_size = f32::from_bits(key.font_size_bits);
        let picture = typesetter
            .rasterize(key)
            .and_then(|image| Picture::new(&image, font_size));
        let sprite = match picture {
            Some(picture) => Some(self.insert(queue, &picture)?),
            None => None,
        };
        self.sprites.insert(key, sprite);
        Ok(sprite)
    }

    /// Whether the glyph has been drawn already.
    pub(crate) fn has(&self, key: CacheKey) -> bool {
        self.sprites.contains_key(&key)
    }

    /// Forgets every image.
    pub(crate) fn clear(&mut self) {
        self.sprites.clear();
        self.shelves = Shelves::default();
    }

    #[cfg(test)]
    pub(crate) fn fill_up(&mut self) {
        self.shelves.y = SIZE[1];
    }

    fn insert(&mut self, queue: &wgpu::Queue, picture: &Picture) -> Result<Sprite, Full> {
        let [width, height] = picture.size;
        let [x, y] = self.shelves.place(picture.size).ok_or(Full)?;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..self.texture.as_image_copy()
            },
            &picture.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(Sprite {
            origin: [x, y],
            size: picture.size,
            offset: picture.offset,
        })
    }
}

/// Places images in rows from top to bottom.
#[derive(Default)]
struct Shelves {
    x: u32,
    y: u32,
    height: u32,
}

impl Shelves {
    fn place(&mut self, [width, height]: [u32; 2]) -> Option<[u32; 2]> {
        if self.x + width > SIZE[0] {
            self.y += self.height;
            self.x = 0;
            self.height = 0;
        }
        if width > SIZE[0] || self.y + height > SIZE[1] {
            return None;
        }
        let place = [self.x, self.y];
        self.x += width;
        self.height = self.height.max(height);
        Some(place)
    }
}

/// Red: the glyph itself. Green: the glyph with its outline. Blue: the square root of the halo,
/// which keeps its faint parts free of steps. Halos of neighbors add up to the halo of the word.
struct Picture {
    size: [u32; 2],
    offset: [i32; 2],
    pixels: Vec<u8>,
}

impl Picture {
    fn new(image: &SwashImage, font_size: f32) -> Option<Self> {
        let placement = image.placement;
        let [glyph_width, glyph_height] = [placement.width as usize, placement.height as usize];
        if glyph_width == 0 || glyph_height == 0 || image.content != SwashContent::Mask {
            return None;
        }
        let outline = (OUTLINE * font_size).max(MIN_OUTLINE);
        let widest = HALO.iter().map(|&(spread, _)| spread).fold(0.0, f32::max);
        let margin =
            outline.ceil() as usize + 1 + (widest * font_size * BLUR_REACH).ceil() as usize;
        let [width, height] = [glyph_width + 2 * margin, glyph_height + 2 * margin];

        let mut fill = vec![0.0; width * height];
        for (y, row) in image.data.chunks_exact(glyph_width).enumerate() {
            let start = (y + margin) * width + margin;
            for (to, &from) in fill[start..start + glyph_width].iter_mut().zip(row) {
                *to = f32::from(from) / 255.0;
            }
        }
        let bold = widen(&fill, width, outline);
        let mut halo = vec![0.0; fill.len()];
        for (spread, share) in HALO {
            add_blurred(&bold, width, spread * font_size, share, &mut halo);
        }
        let byte = |value: f32| (value * 255.0).round() as u8;
        let pixels = fill
            .iter()
            .zip(&bold)
            .zip(&halo)
            .flat_map(|((&fill, &bold), &halo)| {
                [byte(fill), byte(bold), byte(halo.max(0.0).sqrt()), 255]
            })
            .collect();
        Some(Self {
            size: [width as u32, height as u32],
            offset: [
                placement.left - margin as i32,
                -placement.top - margin as i32,
            ],
            pixels,
        })
    }
}

/// This many box blurs in a row come close to a Gaussian blur.
const BOX_BLURS: usize = 3;
/// Distance at which nothing of a blur is left, relative to its spread.
const BLUR_REACH: f32 = 3.2;
/// Wider blurs work on a smaller copy with about this spread: the result looks the same and takes
/// a fraction of the time.
const BLUR_DETAIL: f32 = 5.0;

/// Reach of each box blur for a Gaussian of this spread.
fn box_radius(spread: f32) -> usize {
    (((4.0 * spread * spread + 1.0).sqrt() - 1.0) / 2.0).round() as usize
}

/// Adds a blurred copy of `shape`, multiplied by `share`, to `sum`.
fn add_blurred(shape: &[f32], width: usize, spread: f32, share: f32, sum: &mut [f32]) {
    let step = ((spread / BLUR_DETAIL) as usize).max(1);
    let small_width = width.div_ceil(step);
    let small_height = (shape.len() / width).div_ceil(step);
    let mut small = vec![0.0; small_width * small_height];
    let weight = 1.0 / (step * step) as f32;
    for (y, row) in shape.chunks_exact(width).enumerate() {
        let start = y / step * small_width;
        for (x, pixels) in row.chunks(step).enumerate() {
            small[start + x] += pixels.iter().sum::<f32>() * weight;
        }
    }

    let radius = box_radius(spread / step as f32);
    let mut other = vec![0.0; small.len()];
    for _ in 0..BOX_BLURS {
        // Each call also swaps rows and columns, so two calls blur both directions.
        blur_rows(&small, small_width, radius, &mut other);
        blur_rows(&other, small_height, radius, &mut small);
    }

    // Places between the pixels of the small copy: the two nearest ones and the share of the
    // second.
    let between = |place: usize, count: usize| {
        let exact = ((place as f32 + 0.5) / step as f32 - 0.5).clamp(0.0, (count - 1) as f32);
        let first = exact as usize;
        (first, (first + 1).min(count - 1), exact - first as f32)
    };
    let columns: Vec<_> = (0..width).map(|x| between(x, small_width)).collect();
    for (y, row) in sum.chunks_exact_mut(width).enumerate() {
        let (upper, lower, down) = between(y, small_height);
        let [upper, lower] = [upper, lower].map(|y| &small[y * small_width..][..small_width]);
        for (target, &(left, right, along)) in row.iter_mut().zip(&columns) {
            let mix = |line: &[f32]| line[left] + (line[right] - line[left]) * along;
            let (above, below) = (mix(upper), mix(lower));
            *target += (above + (below - above) * down) * share;
        }
    }
}

/// Grows a shape by `radius` pixels in every direction. The margin must be wide enough.
fn widen(shape: &[f32], width: usize, radius: f32) -> Vec<f32> {
    let reach = radius.ceil() as isize + 1;
    let mut brush = Vec::new();
    for y in -reach..=reach {
        for x in -reach..=reach {
            let coverage = radius + 0.5 - (x as f32).hypot(y as f32);
            if coverage > 0.0 {
                brush.push((y * width as isize + x, coverage.min(1.0)));
            }
        }
    }
    let mut wide = shape.to_vec();
    for (index, &value) in shape.iter().enumerate() {
        if value == 0.0 {
            continue;
        }
        // Deep inside there is nothing left to grow.
        let neighbors = [index - 1, index + 1, index - width, index + width];
        if neighbors.iter().all(|&neighbor| shape[neighbor] == 1.0) {
            continue;
        }
        for &(offset, coverage) in &brush {
            let target = &mut wide[index.wrapping_add_signed(offset)];
            *target = target.max(value * coverage);
        }
    }
    wide
}

/// Averages each pixel with `radius` neighbors on both sides of its row. The result is stored
/// column by column.
fn blur_rows(from: &[f32], width: usize, radius: usize, to: &mut [f32]) {
    let height = from.len() / width;
    let share = 1.0 / (2 * radius + 1) as f32;
    for (y, row) in from.chunks_exact(width).enumerate() {
        let mut sum: f32 = row[..radius.min(width)].iter().sum();
        for x in 0..width {
            sum += row.get(x + radius).copied().unwrap_or(0.0);
            to[x * height + y] = sum * share;
            sum -= if x >= radius { row[x - radius] } else { 0.0 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blur_keeps_the_light_and_spreads_it_evenly() {
        // One bright pixel in a 9 x 7 image.
        let mut image = vec![0.0; 63];
        image[3 * 9 + 4] = 1.0;
        let mut turned = vec![0.0; 63];
        blur_rows(&image, 9, 1, &mut turned);
        let mut blurred = vec![0.0; 63];
        blur_rows(&turned, 7, 1, &mut blurred);
        for y in 0..7 {
            for x in 0..9 {
                let inside = (3..=5).contains(&x) && (2..=4).contains(&y);
                let expected = if inside { 1.0 / 9.0 } else { 0.0 };
                let actual: f32 = blurred[y * 9 + x];
                assert!((actual - expected).abs() < 1e-5, "({x}, {y}): {actual}");
            }
        }
    }

    #[test]
    fn a_wide_blur_is_as_wide_as_a_narrow_one_enlarged() {
        // A block in the middle of a square; both spreads are relative to its size.
        let profile = |scale: usize| {
            let side = 40 * scale;
            let mut shape = vec![0.0; side * side];
            for y in 18 * scale..22 * scale {
                shape[y * side + 18 * scale..y * side + 22 * scale].fill(1.0);
            }
            let mut blurred = vec![0.0; shape.len()];
            add_blurred(&shape, side, 4.0 * scale as f32, 1.0, &mut blurred);
            let total: f32 = blurred.iter().sum::<f32>() / (scale * scale) as f32;
            assert!((total - 16.0).abs() < 0.3, "{scale}: {total}");
            let middle = side / 2 * side;
            [20, 24, 28, 32].map(|x| blurred[middle + x * scale])
        };
        for (narrow, wide) in profile(1).into_iter().zip(profile(10)) {
            assert!((narrow - wide).abs() < 0.01, "{narrow} {wide}");
        }
    }

    #[test]
    fn an_outline_is_equally_wide_on_all_sides() {
        let mut shape = vec![0.0; 21 * 21];
        shape[10 * 21 + 10] = 1.0;
        let wide = widen(&shape, 21, 4.0);
        let at = |x: usize, y: usize| wide[y * 21 + x];
        for (x, y) in [(14, 10), (6, 10), (10, 14), (10, 6)] {
            assert_eq!(at(x, y), 0.5);
        }
        assert_eq!((at(13, 10), at(15, 10), at(14, 14)), (1.0, 0.0, 0.0));
    }

    #[test]
    fn images_never_overlap() {
        let mut shelves = Shelves::default();
        let mut placed: Vec<[u32; 4]> = Vec::new();
        for index in 0_u32.. {
            let [width, height] = [40 + index * 37 % 200, 50 + index * 53 % 150];
            let Some([x, y]) = shelves.place([width, height]) else {
                break;
            };
            assert!(x + width <= SIZE[0] && y + height <= SIZE[1]);
            let overlaps =
                |&[l, t, r, b]: &[u32; 4]| x < r && l < x + width && y < b && t < y + height;
            assert!(!placed.iter().any(overlaps));
            placed.push([x, y, x + width, y + height]);
        }
        assert!(placed.len() > 100);
    }
}
