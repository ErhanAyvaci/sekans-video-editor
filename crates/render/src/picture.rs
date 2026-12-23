//! The picture below the texts: where it comes from and which part of it fills the frame.

use bytemuck::{Pod, Zeroable};

use crate::{
    FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, FrameSource, LIGHT_FORMAT, RenderError,
    STORAGE_FORMAT,
};

/// What lies below the texts. It always fills the whole frame: what is too wide or too high is cut
/// off.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub image: Image<'a>,
    /// The point of the image in the middle of the frame, 0 to 1 from the upper left corner. Moved
    /// as far as needed to keep the edges of the image out of sight.
    pub center: [f32; 2],
    /// 1 shows as much of the image as possible, 4 is the most.
    pub zoom: f32,
}

/// Transparency is ignored.
#[derive(Clone, Copy)]
pub enum Image<'a> {
    /// Tightly packed sRGB RGBA rows, top row first.
    Rgba {
        pixels: &'a [u8],
        width: u32,
        height: u32,
    },
    /// The last frame of a renderer, which is not copied. The renderer must have been made with
    /// the same `wgpu::Device`; wgpu cannot reliably tell devices apart, so this is not checked.
    Frame(&'a FrameRenderer),
}

/// Must match `Crop` in `compositor.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Crop {
    corner: [f32; 2],
    pub(crate) scale: f32,
    exact: u32,
}

impl Crop {
    /// Every pixel as it is.
    pub(crate) const WHOLE: Self = Self {
        corner: [0.0; 2],
        scale: 1.0,
        exact: 1,
    };

    fn new(size: [u32; 2], center: [f32; 2], zoom: f32) -> Self {
        let frame = [FRAME_WIDTH, FRAME_HEIGHT].map(f64::from);
        let size = size.map(f64::from);
        let zoom = if zoom.is_nan() { 1.0 } else { zoom };
        let zoom = f64::from(zoom.clamp(1.0, 4.0));
        let scale = (size[0] / frame[0]).min(size[1] / frame[1]) / zoom;
        // A picture in its own size is never filtered.
        let exact = (scale - 1.0).abs() < 1e-6;
        let corner = [0, 1].map(|axis| {
            let center = center[axis];
            let center = if center.is_nan() { 0.5 } else { center };
            let most = (size[axis] - frame[axis] * scale).max(0.0);
            let corner = f64::from(center) * size[axis] - frame[axis] * scale / 2.0;
            let corner = corner.clamp(0.0, most);
            (if exact { corner.round() } else { corner }) as f32
        });
        Self {
            corner,
            scale: if exact { 1.0 } else { scale as f32 },
            exact: exact.into(),
        }
    }

    pub(crate) fn is_exact(self) -> bool {
        self.exact == 1
    }

    /// First row that the filter needs, and how many.
    pub(crate) fn rows(self, height: u32) -> [u32; 2] {
        let reach = 2.0 * self.scale.max(1.0) + 1.0;
        let first = (self.corner[1] - reach).max(0.0) as u32;
        let last = self.corner[1] + FRAME_HEIGHT as f32 * self.scale + reach;
        let first = first.min(height - 1);
        [first, (last.ceil() as u32).min(height) - first]
    }
}

/// Holds the textures that pictures go through.
#[derive(Default)]
pub(crate) struct PictureTextures {
    uploaded: Option<wgpu::Texture>,
    narrowed: Option<wgpu::Texture>,
}

impl PictureTextures {
    /// The picture on the graphics device and its visible part.
    pub(crate) fn load(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        picture: &Picture,
    ) -> Result<(wgpu::Texture, Crop), RenderError> {
        let texture = match picture.image {
            Image::Frame(renderer) => renderer.source().2.clone(),
            Image::Rgba {
                pixels,
                width,
                height,
            } => {
                let limit = device.limits().max_texture_dimension_2d;
                if width == 0 || height == 0 || width > limit || height > limit {
                    return Err(RenderError::PictureSize {
                        width,
                        height,
                        limit,
                    });
                }
                let (expected, actual) = (
                    u64::from(width) * u64::from(height) * 4,
                    pixels.len() as u64,
                );
                if expected != actual {
                    return Err(RenderError::PictureData { expected, actual });
                }
                let texture = reuse(&mut self.uploaded, [width, height], || {
                    let usage = wgpu::TextureUsages::COPY_DST;
                    create(device, "picture", [width, height], STORAGE_FORMAT, usage)
                });
                queue.write_texture(
                    texture.as_image_copy(),
                    pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: None,
                    },
                    texture.size(),
                );
                texture
            }
        };
        let crop = Crop::new(
            [texture.width(), texture.height()],
            picture.center,
            picture.zoom,
        );
        Ok((texture, crop))
    }

    /// Room for a picture that has its final width but still all its rows.
    pub(crate) fn narrowed(&mut self, device: &wgpu::Device, rows: u32) -> wgpu::Texture {
        let size = [FRAME_WIDTH, rows];
        reuse(&mut self.narrowed, size, || {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
            create(device, "narrowed picture", size, LIGHT_FORMAT, usage)
        })
    }
}

/// The old texture if it has the right size.
fn reuse(
    old: &mut Option<wgpu::Texture>,
    [width, height]: [u32; 2],
    create: impl FnOnce() -> wgpu::Texture,
) -> wgpu::Texture {
    if old
        .as_ref()
        .is_some_and(|old| old.width() != width || old.height() != height)
    {
        *old = None;
    }
    old.get_or_insert_with(create).clone()
}

pub(crate) fn create(
    device: &wgpu::Device,
    label: &str,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_visible_part_never_leaves_the_picture() {
        for size in [
            [1080, 1920],
            [3840, 2160],
            [2160, 3840],
            [1, 1],
            [8192, 3],
            [3, 8192],
            [1081, 1921],
        ] {
            for zoom in [1.0, 1.3, 2.0, 4.0, 0.0, 99.0, f32::NAN, f32::INFINITY] {
                for x in [0.0, 0.3, 0.5, 1.0, -9.0, f32::NAN, f32::NEG_INFINITY] {
                    let crop = Crop::new(size, [x, 1.0 - x], zoom);
                    let ends = [
                        crop.corner[0] + FRAME_WIDTH as f32 * crop.scale,
                        crop.corner[1] + FRAME_HEIGHT as f32 * crop.scale,
                    ];
                    for axis in [0, 1] {
                        assert!(crop.corner[axis] >= 0.0, "{size:?} {zoom} {crop:?}");
                        assert!(ends[axis] <= size[axis] as f32 + 0.01, "{size:?} {crop:?}");
                    }
                    let [first, count] = crop.rows(size[1]);
                    assert!(count > 0 && first + count <= size[1]);
                }
            }
        }
    }

    #[test]
    fn pictures_in_their_own_size_are_copied() {
        let exact = |size, center, zoom| Crop::new(size, center, zoom).is_exact();
        assert!(exact([1080, 1920], [0.5; 2], 1.0));
        assert!(exact([1081, 1920], [0.5; 2], 1.0));
        assert!(exact([2160, 3840], [0.123; 2], 2.0));
        assert!(!exact([1080, 1920], [0.5; 2], 1.01));
        assert_eq!(
            Crop::new([1920, 1920], [0.0, 0.5], 1.0).corner,
            [0.0, 0.0],
            "a center at the edge is moved inside"
        );
    }
}
