use sekans_config::Look;
use sekans_sim::Snapshot;

use crate::{
    Effects, FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT, RenderError, STORAGE_FORMAT, finale,
    post::PostPass,
    readback::Readback,
    scene::{self, Shape},
    scene_pass::ScenePass,
    style::Style,
};

/// Draws snapshots into one offscreen frame texture.
///
/// Works on any device, so the user interface can share its own and show
/// [`display_view`](Self::display_view) without copying.
pub struct FrameRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    display_view: wgpu::TextureView,
    /// Linear light before post-processing: the picture and what feeds its bloom.
    picture: wgpu::TextureView,
    glow: wgpu::TextureView,
    scene_pass: ScenePass,
    post_pass: PostPass,
    readback: Readback,
    /// Kept only for its memory.
    shapes: Vec<Shape>,
}

impl FrameRenderer {
    /// Fails on the OpenGL backend, which cannot view one texture in two formats.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError> {
        let backend = device.adapter_info().backend;
        if backend == wgpu::Backend::Gl {
            return Err(RenderError::UnsupportedBackend(backend));
        }

        let texture = create_target(
            &device,
            "frame",
            STORAGE_FORMAT,
            wgpu::TextureUsages::COPY_SRC,
            // For passes that blend over the finished picture, see `render`.
            &[STORAGE_FORMAT.add_srgb_suffix()],
        );
        let light = |label| {
            create_target(
                &device,
                label,
                LIGHT_FORMAT,
                wgpu::TextureUsages::empty(),
                &[],
            )
            .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let picture = light("picture");
        let glow = light("glow");

        Ok(Self {
            scene_pass: ScenePass::new(&device),
            post_pass: PostPass::new(&device, &picture, &glow),
            readback: Readback::new(&device),
            display_view: texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("frame (display)"),
                ..Default::default()
            }),
            texture,
            picture,
            glow,
            shapes: Vec::new(),
            device,
            queue,
        })
    }

    /// Replaces the contents of the frame texture. Equal input gives equal pixels.
    pub fn render(&mut self, snapshot: &Snapshot, effects: &Effects, look: Look) {
        let style = Style::of(look);
        let shake = finale::shake(snapshot.finale);
        let flash = finale::flash(snapshot.finale);
        let center = snapshot.arena.center;

        scene::build(snapshot, effects, &style, &mut self.shapes);
        self.scene_pass.upload(
            &self.device,
            &self.queue,
            &style,
            &self.shapes,
            center,
            shake,
        );
        self.post_pass.upload(&self.queue, &style, center, flash);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        self.scene_pass
            .draw(&mut encoder, &self.picture, &self.glow, self.shapes.len());
        self.post_pass
            .draw(&mut encoder, &style, &self.display_view);
        // Text belongs here: a pass that loads the frame through an sRGB view, so that it blends
        // in linear light and stays sharp, free of bloom, tone curve and shake.
        self.queue.submit([encoder.finish()]);
    }

    /// The frame as sRGB-encoded bytes in a non-sRGB format, which is what egui expects.
    pub fn display_view(&self) -> &wgpu::TextureView {
        &self.display_view
    }

    /// Returns the last rendered frame as tightly packed sRGB RGBA rows, top row first
    /// ([`FRAME_BYTES`](crate::FRAME_BYTES) bytes). Blocks until the graphics device is done.
    pub fn read_rgba(&self) -> Result<Vec<u8>, RenderError> {
        self.readback.read(&self.device, &self.queue, &self.texture)
    }
}

/// A texture of the size of the frame that can be drawn to and sampled.
fn create_target(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    extra_usage: wgpu::TextureUsages,
    view_formats: &[wgpu::TextureFormat],
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: FRAME_WIDTH,
            height: FRAME_HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | extra_usage,
        view_formats,
    })
}
