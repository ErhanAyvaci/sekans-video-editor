use bytemuck::{Pod, Zeroable};
use sekans_sim::Snapshot;

use crate::{
    FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT,
    machine::{MAX_PIECES, Piece},
    scene::{MATERIALS, Scene, Shape, materials},
    style::{Finish, Machine, Material, SURFACES, Style, Surface},
};

const INITIAL_SHAPE_CAPACITY: usize = 2048;

/// Draws background and shapes into the picture and the glow texture.
pub(crate) struct ScenePass {
    /// For looks without and with finishes, see `HAS_FINISHES` in `scene.wgsl`.
    pipelines: [Pipelines; 2],
    uniforms: wgpu::Buffer,
    shape_buffer: wgpu::Buffer,
}

struct Pipelines {
    background: wgpu::RenderPipeline,
    shapes: wgpu::RenderPipeline,
    background_bindings: wgpu::BindGroup,
    shape_bindings: wgpu::BindGroup,
}

impl ScenePass {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let source = include_str!("scene.wgsl")
            .replace("MATERIAL_COUNT", &MATERIALS.to_string())
            .replace("SURFACE_COUNT", &SURFACES.to_string())
            .replace("MAX_PIECES", &MAX_PIECES.to_string());
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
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
        let pipelines = [false, true].map(|has_finishes| {
            let background = create_pipeline(
                device,
                &shader,
                ["vs_background", "fs_background"],
                has_finishes,
                None,
                wgpu::PrimitiveTopology::TriangleList,
            );
            let shapes = create_pipeline(
                device,
                &shader,
                ["vs_shape", "fs_shape"],
                has_finishes,
                Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Shape>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &Shape::ATTRIBUTES,
                }),
                wgpu::PrimitiveTopology::TriangleStrip,
            );
            Pipelines {
                background_bindings: bindings(&background),
                shape_bindings: bindings(&shapes),
                background,
                shapes,
            }
        });
        Self {
            pipelines,
            uniforms,
            shape_buffer: create_shape_buffer(device, INITIAL_SHAPE_CAPACITY),
        }
    }

    pub(crate) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        style: &Style,
        scene: &Scene,
        snapshot: &Snapshot,
        shake: [f32; 2],
    ) {
        let uniforms = Uniforms::new(style, snapshot, &scene.pieces, shake);
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let bytes: &[u8] = bytemuck::cast_slice(&scene.shapes);
        if bytes.len() as u64 > self.shape_buffer.size() {
            self.shape_buffer = create_shape_buffer(device, scene.shapes.len().next_power_of_two());
        }
        queue.write_buffer(&self.shape_buffer, 0, bytes);
    }

    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::TextureView,
        glow: &wgpu::TextureView,
        style: &Style,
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
        let pipelines = &self.pipelines[usize::from(style.has_finishes())];
        pass.set_pipeline(&pipelines.background);
        pass.set_bind_group(0, &pipelines.background_bindings, &[]);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&pipelines.shapes);
        pass.set_bind_group(0, &pipelines.shape_bindings, &[]);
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
    arena_radius: f32,
    background_center: [f32; 4],
    background_middle: [f32; 4],
    background_edge: [f32; 4],
    pattern_ink: [f32; 4],
    pattern: [f32; 4],
    materials: [MaterialUniform; MATERIALS],
    machine: MachineUniform,
    pieces: [Piece; MAX_PIECES],
    finishes: [FinishUniform; MATERIALS],
}

impl Uniforms {
    fn new(style: &Style, snapshot: &Snapshot, pieces: &[Piece], shake: [f32; 2]) -> Self {
        let background = &style.background;
        let mut table = [Piece::zeroed(); MAX_PIECES];
        table[..pieces.len()].copy_from_slice(pieces);
        let materials = materials(style);
        Self {
            size: [FRAME_WIDTH as f32, FRAME_HEIGHT as f32],
            shake,
            arena_center: snapshot.arena.center,
            background_radius: background.radius,
            arena_radius: snapshot.arena.radius,
            background_center: with(background.center.to_linear(), 1.0),
            background_middle: with(background.middle.to_linear(), 1.0),
            background_edge: with(background.edge.to_linear(), 1.0),
            pattern_ink: with(background.ink.to_linear(), background.ink_strength),
            pattern: background.pattern.numbers(),
            materials: materials.map(Into::into),
            machine: (&style.machine).into(),
            pieces: table,
            finishes: materials.map(|material| material.finish.unwrap_or(Finish::NONE).into()),
        }
    }
}

/// Must match `Machine` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MachineUniform {
    surfaces: [[[f32; 4]; 2]; SURFACES],
    line_core: [f32; 4],
    line_body: [f32; 4],
    line_halo: [f32; 4],
    warmth: [f32; 4],
    bevel: f32,
    brush: f32,
    wear: f32,
    opacity: f32,
    stripe: [f32; 4],
}

impl From<&Machine> for MachineUniform {
    fn from(machine: &Machine) -> Self {
        let line = &machine.line;
        Self {
            surfaces: machine
                .surfaces
                .map(|Surface { light, dark }| [light, dark].map(|color| with(color, 0.0))),
            line_core: with(line.core, line.half_width),
            line_body: with(line.body, 0.0),
            line_halo: with(line.halo, 0.0),
            warmth: with(machine.warmth, 0.0),
            bevel: machine.bevel,
            brush: machine.brush,
            wear: machine.wear,
            opacity: machine.opacity,
            stripe: with(machine.stripe.color, machine.stripe.width),
        }
    }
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
    has_finish: f32,
    unused: f32,
}

/// Must match `Finish` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FinishUniform {
    glint: [f32; 4],
    sheen: [f32; 4],
    bounce: [f32; 4],
    stripe: [f32; 4],
    low: [f32; 4],
    opacity: f32,
    mirror: f32,
    sweep: f32,
    brush: f32,
    steps: f32,
    unused: [f32; 3],
}

impl From<Finish> for FinishUniform {
    fn from(finish: Finish) -> Self {
        Self {
            glint: with(finish.glint.light, finish.glint.radius),
            sheen: with(finish.sheen.light, finish.sheen.radius),
            bounce: with(finish.bounce, finish.bounce_from),
            stripe: with(finish.stripe.color, finish.stripe.width),
            low: with(finish.low, finish.low_share),
            opacity: finish.opacity,
            mirror: finish.mirror,
            sweep: finish.sweep,
            brush: finish.brush,
            steps: finish.steps,
            unused: [0.0; 3],
        }
    }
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
            has_finish: f32::from(u8::from(material.finish.is_some())),
            unused: 0.0,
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
    has_finishes: bool,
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
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("HAS_FINISHES", f64::from(u8::from(has_finishes)))],
                ..Default::default()
            },
            targets: &[target.clone(), target],
        }),
        multiview_mask: None,
        cache: None,
    })
}
