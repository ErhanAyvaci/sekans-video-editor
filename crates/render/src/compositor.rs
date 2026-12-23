//! Puts the frame of the editor together: a picture and the texts on top of it.

use bytemuck::{Pod, Zeroable};

use crate::{
    FRAME_HEIGHT, FRAME_WIDTH, FrameSource, LIGHT_FORMAT, Picture, Rect, RenderError,
    STORAGE_FORMAT, Text,
    picture::{Crop, PictureTextures, create},
    quads::{BOX, FILL, HALO, OUTLINE, Quad, QuadPass},
    readback::ReadBuffer,
    renderer::{check_backend, create_target},
    title::{Motion, Title, Titles},
};

/// Draws pictures with texts into one offscreen frame texture, for the preview and the export of
/// the editor alike.
///
/// Like [`FrameRenderer`](crate::FrameRenderer) it works on any device and can be read with a
/// [`FrameReader`](crate::FrameReader). Equal input gives equal pixels.
pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    display_view: wgpu::TextureView,
    pictures: PictureTextures,
    /// Stands in for a missing picture and missing texts: black and transparent.
    blank: wgpu::TextureView,
    titles: Titles,
    quads: QuadPass,
    /// All texts of the frame.
    texts: Layer,
    /// A single text that is faded or moved as a whole.
    single: Layer,
    crop: wgpu::Buffer,
    motion: wgpu::Buffer,
    motion_bindings: wgpu::BindGroup,
    narrow_pipeline: wgpu::RenderPipeline,
    compose_pipeline: wgpu::RenderPipeline,
    motion_pipeline: wgpu::RenderPipeline,
    readback: ReadBuffer,
}

struct Layer {
    view: wgpu::TextureView,
    /// Holds nothing of this frame yet.
    fresh: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Texts,
    Single,
}

/// Must match `Move` in `compositor.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Move {
    corner: [f32; 2],
    size: [f32; 2],
    pivot: [f32; 2],
    target_pivot: [f32; 2],
    scale: f32,
    opacity: f32,
    frame: [f32; 2],
}

impl Compositor {
    /// Fails on the OpenGL backend, like [`FrameRenderer::new`](crate::FrameRenderer::new).
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError> {
        check_backend(&device)?;
        let layer = |label| Layer {
            view: create_target(&device, label, LIGHT_FORMAT, wgpu::TextureUsages::empty())
                .create_view(&wgpu::TextureViewDescriptor::default()),
            fresh: true,
        };
        let (texts, single) = (layer("texts"), layer("single text"));
        let uniforms = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let motion = uniforms("motion", size_of::<Move>());

        let shader = device.create_shader_module(wgpu::include_wgsl!("compositor.wgsl"));
        let fullscreen = wgpu::PrimitiveTopology::TriangleList;
        let pipeline = |stages, topology, format, blend| {
            create_pipeline(&device, &shader, stages, topology, format, blend)
        };
        let motion_pipeline = pipeline(
            ["vs_move", "fs_move"],
            wgpu::PrimitiveTopology::TriangleStrip,
            LIGHT_FORMAT,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("single text"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let motion_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("motion"),
            layout: &motion_pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, motion.as_entire_binding()),
                entry(1, wgpu::BindingResource::TextureView(&single.view)),
                entry(2, wgpu::BindingResource::Sampler(&sampler)),
            ],
        });
        let texture = create_target(
            &device,
            "composed frame",
            STORAGE_FORMAT,
            wgpu::TextureUsages::COPY_SRC,
        );
        // New textures are zero.
        let usage = wgpu::TextureUsages::empty();
        let blank = create(&device, "blank", [1, 1], STORAGE_FORMAT, usage);

        Ok(Self {
            narrow_pipeline: pipeline(
                ["vs_fullscreen", "fs_narrow"],
                fullscreen,
                LIGHT_FORMAT,
                None,
            ),
            compose_pipeline: pipeline(
                ["vs_fullscreen", "fs_compose"],
                fullscreen,
                STORAGE_FORMAT,
                None,
            ),
            motion_pipeline,
            motion_bindings,
            motion,
            crop: uniforms("crop", size_of::<Crop>()),
            quads: QuadPass::new(&device, &queue),
            titles: Titles::new(),
            pictures: PictureTextures::default(),
            blank: view(&blank),
            readback: ReadBuffer::new(&device),
            display_view: view(&texture),
            texture,
            texts,
            single,
            device,
            queue,
        })
    }

    /// Replaces the contents of the frame texture. Without a picture the texts lie on black; later
    /// texts lie on top of earlier ones. After an error the frame is the same as before.
    pub fn render(&mut self, picture: Option<Picture>, texts: &[Text]) -> Result<(), RenderError> {
        let loaded = picture
            .map(|picture| self.pictures.load(&self.device, &self.queue, &picture))
            .transpose()?;

        self.texts.fresh = true;
        for text in texts {
            self.add(text);
        }
        self.flush(Target::Texts);

        let (source, crop, height) = match &loaded {
            Some((texture, crop)) => (view(texture), *crop, texture.height()),
            None => (self.blank.clone(), Crop::WHOLE, 1),
        };
        self.queue
            .write_buffer(&self.crop, 0, bytemuck::bytes_of(&crop));
        let mut encoder = self.encoder();
        let narrowed = if crop.is_exact() {
            self.blank.clone()
        } else {
            let narrowed = view(&self.pictures.narrowed(&self.device, height));
            let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("narrow"),
                layout: &self.narrow_pipeline.get_bind_group_layout(0),
                entries: &[
                    entry(0, self.crop.as_entire_binding()),
                    entry(1, wgpu::BindingResource::TextureView(&source)),
                ],
            });
            let mut pass = begin(&mut encoder, "narrow", &narrowed, true);
            let [first, count] = crop.rows(height);
            pass.set_scissor_rect(0, first, FRAME_WIDTH, count);
            pass.set_pipeline(&self.narrow_pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            narrowed
        };
        let texts = if self.texts.fresh {
            &self.blank
        } else {
            &self.texts.view
        };
        let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("compose"),
            layout: &self.compose_pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, self.crop.as_entire_binding()),
                entry(1, wgpu::BindingResource::TextureView(&source)),
                entry(2, wgpu::BindingResource::TextureView(&narrowed)),
                entry(3, wgpu::BindingResource::TextureView(texts)),
            ],
        });
        let mut pass = begin(&mut encoder, "compose", &self.display_view, true);
        pass.set_pipeline(&self.compose_pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        Ok(())
    }

    /// Where the text lies when it is at rest, with its box if it has one. `None` if there is
    /// nothing to see, such as for an empty text. Does not depend on the frame number.
    pub fn text_bounds(&mut self, text: &Text) -> Option<Rect> {
        let title = self.titles.get(text)?;
        let [x, y] = title.place(text.center);
        Some(title.bounds.moved(x, y))
    }

    /// The frame as sRGB-encoded bytes in a non-sRGB format, which is what egui expects.
    pub fn display_view(&self) -> &wgpu::TextureView {
        &self.display_view
    }

    /// Returns the last frame like [`FrameRenderer::read_rgba`](crate::FrameRenderer::read_rgba).
    pub fn read_rgba(&self) -> Result<Vec<u8>, RenderError> {
        self.readback.read(&self.device, &self.queue, &self.texture)
    }

    fn add(&mut self, text: &Text) {
        let Some(motion) = Motion::of(text) else {
            return;
        };
        let Some(title) = self.titles.get(text) else {
            return;
        };
        let place = title.place(text.center);
        if motion == Motion::STILL {
            self.draw(&title, place, Target::Texts);
            return;
        }

        // Drawn at rest in the middle of a layer of its own, where even its halo has room. So all
        // its parts fade together and its letters keep their shapes.
        self.flush(Target::Texts);
        self.single.fresh = true;
        let Rect {
            left,
            top,
            right,
            bottom,
        } = title.bounds;
        let middle = [f32::midpoint(left, right), f32::midpoint(top, bottom)];
        let frame = [FRAME_WIDTH as f32, FRAME_HEIGHT as f32];
        let origin = [0, 1].map(|axis| (frame[axis] / 2.0 - middle[axis]).round());
        self.draw(&title, origin, Target::Single);
        self.flush(Target::Single);
        if self.single.fresh {
            return;
        }

        // Halos reach almost as far as the letters are high.
        let reach = title.font_size.ceil() + 4.0;
        let corners = [[left - reach, top - reach], [right + reach, bottom + reach]];
        let [from, to] = corners
            .map(|corner| [0, 1].map(|axis| (origin[axis] + corner[axis]).clamp(0.0, frame[axis])));
        let below = motion.drop * title.font_size;
        let motion = Move {
            corner: from,
            size: [to[0] - from[0], to[1] - from[1]],
            pivot: [origin[0] + middle[0], origin[1] + middle[1]],
            target_pivot: [place[0] + middle[0], place[1] + middle[1] + below],
            scale: motion.scale,
            opacity: motion.opacity,
            frame,
        };
        self.queue
            .write_buffer(&self.motion, 0, bytemuck::bytes_of(&motion));
        let mut encoder = self.encoder();
        let mut pass = begin(&mut encoder, "motion", &self.texts.view, self.texts.fresh);
        pass.set_pipeline(&self.motion_pipeline);
        pass.set_bind_group(0, &self.motion_bindings, &[]);
        pass.draw(0..4, 0..1);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        self.texts.fresh = false;
    }

    /// Collects the quads of a text. They are only drawn by [`flush`](Self::flush).
    fn draw(&mut self, title: &Title, [x, y]: [f32; 2], target: Target) {
        if let Some(back) = &title.look.back {
            let bounds = title.bounds.moved(x, y);
            let size = [bounds.right - bounds.left, bounds.bottom - bounds.top];
            let mut quad = Quad::capsule(BOX, [bounds.left, bounds.top], size, 0.0, back.color);
            quad.detail[1] = title.corner_radius();
            self.quads.quads.push(quad);
        }
        let paint = &title.look.paint;
        let halo_drop = (paint.halo_drop * title.font_size).round();
        // All halos lie below all outlines, and those below all letters.
        for (kind, color, drop) in [
            (HALO, paint.halo, halo_drop),
            (OUTLINE, paint.outline, 0.0),
            (FILL, paint.fill, 0.0),
        ] {
            if color == [0.0; 4] {
                continue;
            }
            for glyph in &title.glyphs {
                let typesetter = &mut self.titles.typesetter;
                let mut sprite = self.quads.atlas.sprite(&self.queue, typesetter, glyph.key);
                if sprite.is_err() {
                    // Draw what needs the old images, then start over with an empty texture. It is
                    // larger than any single image.
                    self.flush(target);
                    self.quads.atlas.clear();
                    let typesetter = &mut self.titles.typesetter;
                    sprite = self.quads.atlas.sprite(&self.queue, typesetter, glyph.key);
                }
                let Ok(Some(sprite)) = sprite else { continue };
                self.quads.quads.push(Quad {
                    origin: [
                        x + (glyph.x + sprite.offset[0]) as f32,
                        y + (glyph.y + sprite.offset[1]) as f32 + drop,
                    ],
                    size: sprite.size.map(|side| side as f32),
                    detail: sprite.origin.map(|place| place as f32),
                    kind,
                    color,
                    low: color,
                    span: Quad::NO_SPAN,
                });
            }
        }
    }

    /// Draws the collected quads.
    fn flush(&mut self, target: Target) {
        if self.quads.quads.is_empty() {
            return;
        }
        self.quads.upload(&self.device, &self.queue);
        let mut encoder = self.encoder();
        let layer = match target {
            Target::Texts => &mut self.texts,
            Target::Single => &mut self.single,
        };
        self.quads.draw(&mut encoder, &layer.view, layer.fresh);
        layer.fresh = false;
        self.queue.submit([encoder.finish()]);
        self.quads.quads.clear();
    }

    fn encoder(&self) -> wgpu::CommandEncoder {
        let label = Some("compositor");
        self.device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label })
    }
}

impl FrameSource for Compositor {
    fn source(&self) -> (&wgpu::Device, &wgpu::Queue, &wgpu::Texture) {
        (&self.device, &self.queue, &self.texture)
    }
}

fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    clear: bool,
) -> wgpu::RenderPass<'a> {
    let load = if clear {
        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
    } else {
        wgpu::LoadOp::Load
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    [vertex, fragment]: [&str; 2],
    topology: wgpu::PrimitiveTopology,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
