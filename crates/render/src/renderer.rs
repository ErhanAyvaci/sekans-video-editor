use sekans_config::{Look, TextConfig};
use sekans_sim::Snapshot;

use crate::{
    Effects, FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT, RenderError, STORAGE_FORMAT, finale,
    overlay::Overlay,
    post::PostPass,
    readback::{FrameSource, ReadBuffer},
    scene::Scene,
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
    /// Texts on a transparent background.
    overlay_view: wgpu::TextureView,
    scene_pass: ScenePass,
    overlay: Overlay,
    post_pass: PostPass,
    readback: ReadBuffer,
    /// Kept only for its memory.
    scene: Scene,
}

impl FrameRenderer {
    /// Fails on the OpenGL backend, for which nothing here is made or tested.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError> {
        check_backend(&device)?;
        let texture = create_target(
            &device,
            "frame",
            STORAGE_FORMAT,
            wgpu::TextureUsages::COPY_SRC,
        );
        let light = |label| {
            create_target(&device, label, LIGHT_FORMAT, wgpu::TextureUsages::empty())
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let picture = light("picture");
        let glow = light("glow");
        let overlay_view = light("overlay");

        Ok(Self {
            scene_pass: ScenePass::new(&device),
            overlay: Overlay::new(&device, &queue),
            post_pass: PostPass::new(&device, &picture, &glow, &overlay_view),
            readback: ReadBuffer::new(&device),
            display_view: texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("frame (display)"),
                ..Default::default()
            }),
            texture,
            picture,
            glow,
            overlay_view,
            scene: Scene::default(),
            device,
            queue,
        })
    }

    /// Sets the texts of the following frames. Cheap if they are the same as before. Until the
    /// first call no texts are drawn, only the progress bar.
    pub fn set_texts(&mut self, texts: &TextConfig) {
        self.overlay.set_texts(texts);
    }

    /// Replaces the contents of the frame texture. Equal input and equal texts give equal pixels.
    pub fn render(&mut self, snapshot: &Snapshot, effects: &Effects, look: Look) {
        let style = Style::of(look);
        let shake = finale::shake(snapshot.finale);
        let flash = finale::flash(snapshot.finale);
        let center = snapshot.arena.center;

        self.scene.build(snapshot, effects, &style);
        self.scene_pass.upload(
            &self.device,
            &self.queue,
            &style,
            &self.scene,
            snapshot,
            shake,
        );
        self.overlay
            .upload(&self.device, &self.queue, snapshot, &style);
        self.post_pass.upload(&self.queue, &style, center, flash);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        self.scene_pass.draw(
            &mut encoder,
            &self.picture,
            &self.glow,
            &style,
            self.scene.shapes.len(),
        );
        self.overlay.draw(&mut encoder, &self.overlay_view);
        self.post_pass
            .draw(&mut encoder, &style, &self.display_view);
        self.queue.submit([encoder.finish()]);
    }

    /// The frame as sRGB-encoded bytes in a non-sRGB format, which is what egui expects.
    pub fn display_view(&self) -> &wgpu::TextureView {
        &self.display_view
    }

    /// Returns the last rendered frame as tightly packed sRGB RGBA rows, top row first
    /// ([`FRAME_BYTES`](crate::FRAME_BYTES) bytes). Blocks until the graphics device is done; use
    /// a [`FrameReader`](crate::FrameReader) for a whole video.
    pub fn read_rgba(&self) -> Result<Vec<u8>, RenderError> {
        self.readback.read(&self.device, &self.queue, &self.texture)
    }
}

impl FrameSource for FrameRenderer {
    fn source(&self) -> (&wgpu::Device, &wgpu::Queue, &wgpu::Texture) {
        (&self.device, &self.queue, &self.texture)
    }
}

/// Nothing here is made or tested for OpenGL.
pub(crate) fn check_backend(device: &wgpu::Device) -> Result<(), RenderError> {
    match device.adapter_info().backend {
        wgpu::Backend::Gl => Err(RenderError::UnsupportedBackend(wgpu::Backend::Gl)),
        _ => Ok(()),
    }
}

/// A texture of the size of the frame that can be drawn to and sampled.
pub(crate) fn create_target(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    extra_usage: wgpu::TextureUsages,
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
        view_formats: &[],
    })
}
