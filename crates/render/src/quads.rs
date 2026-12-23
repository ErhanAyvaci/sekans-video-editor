//! Draws glyphs and rounded boxes as rectangles into a transparent layer of the size of the frame.

use bytemuck::{Pod, Zeroable};

use crate::{FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT, atlas::Atlas};

const INITIAL_QUADS: usize = 512;

/// Must match `Quad` in `overlay.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Quad {
    pub(crate) origin: [f32; 2],
    pub(crate) size: [f32; 2],
    pub(crate) detail: [f32; 2],
    pub(crate) kind: u32,
    /// Premultiplied linear light. Light without opacity is added to what lies below.
    pub(crate) color: [f32; 4],
    /// The color runs from `color` to this one between the two heights of `span`.
    pub(crate) low: [f32; 4],
    pub(crate) span: [f32; 2],
}

impl Quad {
    const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Uint32, 4 => Float32x4,
        5 => Float32x4, 6 => Float32x2
    ];

    /// The span of a quad that has only one color.
    pub(crate) const NO_SPAN: [f32; 2] = [0.0, 1.0];

    /// A box with round ends, grown by `margin` for the light around it.
    pub(crate) fn capsule(
        kind: u32,
        corner: [f32; 2],
        [w, h]: [f32; 2],
        margin: f32,
        color: [f32; 4],
    ) -> Self {
        Self::rounded(kind, corner, [w, h], margin, w.min(h) / 2.0, color)
    }

    /// The same with corners of the given radius.
    pub(crate) fn rounded(
        kind: u32,
        [x, y]: [f32; 2],
        [w, h]: [f32; 2],
        margin: f32,
        radius: f32,
        color: [f32; 4],
    ) -> Self {
        Self {
            origin: [x - margin, y - margin],
            size: [w + 2.0 * margin, h + 2.0 * margin],
            detail: [margin, radius],
            kind,
            color,
            low: color,
            span: Self::NO_SPAN,
        }
    }
}

pub(crate) const FILL: u32 = 0;
pub(crate) const OUTLINE: u32 = 1;
pub(crate) const HALO: u32 = 2;
pub(crate) const BOX: u32 = 3;
pub(crate) const BOX_LIGHT: u32 = 4;

/// The rectangles of one pass and the glyph images they show.
pub(crate) struct QuadPass {
    pub(crate) atlas: Atlas,
    /// From back to front.
    pub(crate) quads: Vec<Quad>,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
    buffer: wgpu::Buffer,
}

impl QuadPass {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let pipeline = create_pipeline(device);
        let atlas = Atlas::new(device);
        let frame_size = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let size = [FRAME_WIDTH as f32, FRAME_HEIGHT as f32, 0.0, 0.0];
        queue.write_buffer(&frame_size, 0, bytemuck::bytes_of(&size));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&atlas.view()),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: frame_size.as_entire_binding(),
                },
            ],
        });
        Self {
            atlas,
            quads: Vec::new(),
            pipeline,
            bindings,
            buffer: create_quad_buffer(device, INITIAL_QUADS),
        }
    }

    /// Hands `quads` to the graphics device.
    pub(crate) fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let bytes: &[u8] = bytemuck::cast_slice(&self.quads);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = create_quad_buffer(device, self.quads.len().next_power_of_two());
        }
        queue.write_buffer(&self.buffer, 0, bytes);
    }

    /// Draws the uploaded quads, on an empty layer if `clear` is set.
    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: bool,
    ) {
        let load = if clear {
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
        } else {
            wgpu::LoadOp::Load
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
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
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..4, 0..self.quads.len() as u32);
    }
}

fn create_quad_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("overlay quads"),
        size: (capacity * size_of::<Quad>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("overlay.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("overlay"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_quad"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Quad>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &Quad::ATTRIBUTES,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_quad"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: LIGHT_FORMAT,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
