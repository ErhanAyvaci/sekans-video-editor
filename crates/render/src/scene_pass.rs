use bytemuck::{Pod, Zeroable};
use sekans_sim::Snapshot;

use crate::{
    FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT,
    scene::{Arms, MATERIALS, MAX_ARMS, Shape, materials},
    style::{Material, Style},
};

const INITIAL_SHAPE_CAPACITY: usize = 2048;

/// Draws background and shapes into the picture and the glow texture.
pub(crate) struct ScenePass {
    background: wgpu::RenderPipeline,
    shapes: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    background_bindings: wgpu::BindGroup,
    shape_bindings: wgpu::BindGroup,
    shape_buffer: wgpu::Buffer,
}

impl ScenePass {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let source = include_str!("scene.wgsl")
            .replace("MATERIAL_COUNT", &MATERIALS.to_string())
            .replace("MAX_ARMS", &MAX_ARMS.to_string());
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let background = create_pipeline(
            device,
            &shader,
            ["vs_background", "fs_background"],
            None,
            wgpu::PrimitiveTopology::TriangleList,
        );
        let shapes = create_pipeline(
            device,
            &shader,
            ["vs_shape", "fs_shape"],
            Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Shape>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &Shape::ATTRIBUTES,
            }),
            wgpu::PrimitiveTopology::TriangleStrip,
        );
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene uniforms"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = |pipeline: &wgpu::RenderPipeline| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                }],
            })
        };
        Self {
            background_bindings: bindings(&background),
            shape_bindings: bindings(&shapes),
            background,
            shapes,
            uniforms,
            shape_buffer: create_shape_buffer(device, INITIAL_SHAPE_CAPACITY),
        }
    }

    pub(crate) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        style: &Style,
        shapes: &[Shape],
        snapshot: &Snapshot,
        shake: [f32; 2],
    ) {
        let uniforms = Uniforms::new(style, snapshot, shake);
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let bytes: &[u8] = bytemuck::cast_slice(shapes);
        if bytes.len() as u64 > self.shape_buffer.size() {
            self.shape_buffer = create_shape_buffer(device, shapes.len().next_power_of_two());
        }
        queue.write_buffer(&self.shape_buffer, 0, bytes);
    }

    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::TextureView,
        glow: &wgpu::TextureView,
        shape_count: usize,
    ) {
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[attachment(picture), attachment(glow)],
            ..Default::default()
        });
        pass.set_pipeline(&self.background);
        pass.set_bind_group(0, &self.background_bindings, &[]);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.shapes);
        pass.set_bind_group(0, &self.shape_bindings, &[]);
        pass.set_vertex_buffer(0, self.shape_buffer.slice(..));
        pass.draw(0..4, 0..shape_count as u32);
    }
}

/// Must match `Frame` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    size: [f32; 2],
    shake: [f32; 2],
    arena_center: [f32; 2],
    background_radius: f32,
    arm_count: u32,
    background_center: [f32; 4],
    background_middle: [f32; 4],
    background_edge: [f32; 4],
    materials: [MaterialUniform; MATERIALS],
    arms: [ArmUniform; MAX_ARMS],
}

impl Uniforms {
    fn new(style: &Style, snapshot: &Snapshot, shake: [f32; 2]) -> Self {
        let background = &style.background;
        let arms = Arms::of(snapshot);
        let mut table = [ArmUniform::zeroed(); MAX_ARMS];
        for (place, arm) in table.iter_mut().zip(arms.list) {
            let [start, end] = arm.ends;
            *place = ArmUniform {
                start: [0, 1].map(|axis| start[axis] - arms.center[axis]),
                way: [0, 1].map(|axis| end[axis] - start[axis]),
                half_width: arm.thickness / 2.0,
                unused: [0.0; 3],
            };
        }
        Self {
            size: [FRAME_WIDTH as f32, FRAME_HEIGHT as f32],
            shake,
            arena_center: snapshot.arena.center,
            background_radius: background.radius,
            arm_count: arms.list.len() as u32,
            background_center: with(background.center.to_linear(), 1.0),
            background_middle: with(background.middle.to_linear(), 1.0),
            background_edge: with(background.edge.to_linear(), 1.0),
            materials: materials(style).map(Into::into),
            arms: table,
        }
    }
}

/// Must match `Arm` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ArmUniform {
    start: [f32; 2],
    way: [f32; 2],
    half_width: f32,
    unused: [f32; 3],
}

/// Must match `Material` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    core: [f32; 4],
    body: [f32; 4],
    halo: [f32; 4],
    rim_from: f32,
    relief: f32,
    unused: [f32; 2],
}

impl From<Material> for MaterialUniform {
    fn from(material: Material) -> Self {
        let [core_from, core_to] = material.core_edge;
        Self {
            core: with(material.core, core_from),
            body: with(material.body, core_to),
            halo: with(material.halo, material.rim),
            rim_from: material.rim_from,
            relief: material.relief,
            unused: [0.0; 2],
        }
    }
}

fn with([r, g, b]: [f32; 3], a: f32) -> [f32; 4] {
    [r, g, b, a]
}

fn create_shape_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shapes"),
        size: (capacity * size_of::<Shape>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    [vertex, fragment]: [&str; 2],
    instances: Option<wgpu::VertexBufferLayout<'_>>,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    let target = Some(wgpu::ColorTargetState {
        format: LIGHT_FORMAT,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: if instances.is_some() {
                std::slice::from_ref(&instances)
            } else {
                &[]
            },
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
            targets: &[target.clone(), target],
        }),
        multiview_mask: None,
        cache: None,
    })
}
