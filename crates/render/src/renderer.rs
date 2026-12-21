use bytemuck::{Pod, Zeroable};

use crate::{Circle, FRAME_HEIGHT, FRAME_WIDTH, RenderError, Scene, readback::Readback};

/// The texture stores sRGB-encoded bytes. Drawing goes through the sRGB view, so blending
/// happens in linear light; the preview and the export use the encoded bytes unchanged.
const STORAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DRAW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

const INITIAL_CIRCLE_CAPACITY: usize = 1024;

/// Draws scenes into one offscreen frame texture.
///
/// Works on any device, so the user interface can share its own and show
/// [`display_view`](Self::display_view) without copying.
pub struct FrameRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    draw_view: wgpu::TextureView,
    display_view: wgpu::TextureView,
    circle_pipeline: wgpu::RenderPipeline,
    circle_buffer: wgpu::Buffer,
    readback: Readback,
}

impl FrameRenderer {
    /// Fails on the OpenGL backend, which cannot view one texture in two formats.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError> {
        let backend = device.adapter_info().backend;
        if backend == wgpu::Backend::Gl {
            return Err(RenderError::UnsupportedBackend(backend));
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frame"),
            size: wgpu::Extent3d {
                width: FRAME_WIDTH,
                height: FRAME_HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: STORAGE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[DRAW_FORMAT],
        });
        let draw_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("frame (draw)"),
            format: Some(DRAW_FORMAT),
            ..Default::default()
        });
        let display_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("frame (display)"),
            ..Default::default()
        });

        Ok(Self {
            circle_pipeline: create_circle_pipeline(&device),
            circle_buffer: create_circle_buffer(&device, INITIAL_CIRCLE_CAPACITY),
            readback: Readback::new(&device),
            device,
            queue,
            texture,
            draw_view,
            display_view,
        })
    }

    /// Replaces the contents of the frame texture with `scene`.
    pub fn render(&mut self, scene: &Scene) {
        let instances: Vec<CircleInstance> = scene.circles.iter().map(Into::into).collect();
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if bytes.len() as u64 > self.circle_buffer.size() {
            self.circle_buffer =
                create_circle_buffer(&self.device, instances.len().next_power_of_two());
        }
        self.queue.write_buffer(&self.circle_buffer, 0, bytes);

        let [r, g, b] = scene.background.to_linear().map(f64::from);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.draw_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            if !instances.is_empty() {
                pass.set_pipeline(&self.circle_pipeline);
                pass.set_vertex_buffer(0, self.circle_buffer.slice(..));
                pass.draw(0..4, 0..instances.len() as u32);
            }
        }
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

/// Per-circle vertex data; must match `Instance` in `circle.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CircleInstance {
    center: [f32; 2],
    radius: f32,
    half_stroke: f32,
    color: [f32; 4],
}

impl CircleInstance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Float32x4];
}

impl From<&Circle> for CircleInstance {
    fn from(circle: &Circle) -> Self {
        let [r, g, b] = circle.color.to_linear();
        Self {
            center: circle.center,
            radius: circle.radius,
            half_stroke: circle.stroke.map_or(-1.0, |width| width / 2.0),
            color: [r, g, b, 1.0],
        }
    }
}

fn create_circle_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("circles"),
        size: (capacity * size_of::<CircleInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_circle_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("circle.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("circles"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[
                    ("frame_width", f64::from(FRAME_WIDTH)),
                    ("frame_height", f64::from(FRAME_HEIGHT)),
                ],
                ..Default::default()
            },
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<CircleInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &CircleInstance::ATTRIBUTES,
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
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: DRAW_FORMAT,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
