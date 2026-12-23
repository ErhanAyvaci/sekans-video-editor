use bytemuck::{Pod, Zeroable};

use crate::{FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT, STORAGE_FORMAT, style::Style};

/// Each level is half as large as the one before; the first is half the frame. The last one is
/// 8x15 pixels, which reaches across most of the picture.
const LEVELS: u32 = 7;

/// How much brighter the glow gets at the height of the finale flash.
const FLASH_GLOW: f32 = 0.8;

/// Turns the light of the scene into the final picture: bloom, flash, tone curve, the
/// overlay with the texts, and dithering.
pub(crate) struct PostPass {
    shrink: wgpu::RenderPipeline,
    enlarge: wgpu::RenderPipeline,
    /// For clear and for old screens, see `IS_OLD_SCREEN` in `post.wgsl`.
    finish: [(wgpu::RenderPipeline, wgpu::BindGroup); 2],
    uniforms: wgpu::Buffer,
    levels: Vec<wgpu::TextureView>,
    /// Reads the level before; the first one reads the glow of the scene.
    shrink_bindings: Vec<wgpu::BindGroup>,
    /// Reads the level after.
    enlarge_bindings: Vec<wgpu::BindGroup>,
}

impl PostPass {
    pub(crate) fn new(
        device: &wgpu::Device,
        picture: &wgpu::TextureView,
        glow: &wgpu::TextureView,
        overlay: &wgpu::TextureView,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("post.wgsl"));
        // The weight of the smaller level is the blend constant.
        let add_weighted = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let shrink = create_pipeline(device, &shader, "fs_shrink", &[], LIGHT_FORMAT, None);
        let enlarge = create_pipeline(
            device,
            &shader,
            "fs_enlarge",
            &[],
            LIGHT_FORMAT,
            Some(wgpu::BlendState {
                color: add_weighted,
                alpha: add_weighted,
            }),
        );

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom"),
            size: wgpu::Extent3d {
                width: FRAME_WIDTH / 2,
                height: FRAME_HEIGHT / 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LIGHT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let levels: Vec<_> = (0..LEVELS)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("bloom level"),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bloom"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("finish uniforms"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let source_entries = |source| {
            [
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ]
        };
        let reading = |pipeline: &wgpu::RenderPipeline, source| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bloom"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &source_entries(source),
            })
        };
        let finish = [0.0, 1.0].map(|is_old| {
            let constants = [("IS_OLD_SCREEN", is_old)];
            let finish = create_pipeline(
                device,
                &shader,
                "fs_finish",
                &constants,
                STORAGE_FORMAT,
                None,
            );
            let [bloom, smooth] = source_entries(&levels[0]);
            let finish_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("finish"),
                layout: &finish.get_bind_group_layout(0),
                entries: &[
                    bloom,
                    smooth,
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(picture),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(overlay),
                    },
                ],
            });
            (finish, finish_bindings)
        });
        Self {
            shrink_bindings: std::iter::once(glow)
                .chain(&levels[..levels.len() - 1])
                .map(|source| reading(&shrink, source))
                .collect(),
            enlarge_bindings: levels[1..]
                .iter()
                .map(|source| reading(&enlarge, source))
                .collect(),
            shrink,
            enlarge,
            finish,
            uniforms,
            levels,
        }
    }

    /// `flash` is the strength of the finale flash, 0.0..=1.0.
    pub(crate) fn upload(
        &self,
        queue: &wgpu::Queue,
        style: &Style,
        flash_center: [f32; 2],
        flash: f32,
    ) {
        let uniforms = Uniforms {
            flash: style.flash.map(|channel| channel * flash),
            bloom_strength: style
                .bloom
                .as_ref()
                .map_or(0.0, |bloom| bloom.strength * (1.0 + FLASH_GLOW * flash)),
            flash_center,
            shoulder: style.shoulder,
            grain: style.grain,
            block: style.screen.block,
            lines: style.screen.lines,
            line_gap: style.screen.line_gap,
            unused: 0.0,
        };
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
    }

    /// Overwrites `target`, which must have the raw (not sRGB) format of the frame.
    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        style: &Style,
        target: &wgpu::TextureView,
    ) {
        const OVERWRITE: wgpu::LoadOp<wgpu::Color> = wgpu::LoadOp::Clear(wgpu::Color::BLACK);

        if let Some(bloom) = &style.bloom {
            for (bindings, level) in self.shrink_bindings.iter().zip(&self.levels) {
                fullscreen(encoder, &self.shrink, bindings, level, OVERWRITE, 1.0);
            }
            for (bindings, level) in self.enlarge_bindings.iter().zip(&self.levels).rev() {
                let weight = f64::from(bloom.spread);
                fullscreen(
                    encoder,
                    &self.enlarge,
                    bindings,
                    level,
                    wgpu::LoadOp::Load,
                    weight,
                );
            }
        }
        let is_old = style.screen.block > 0.0 || style.screen.lines > 0.0;
        let (finish, finish_bindings) = &self.finish[usize::from(is_old)];
        fullscreen(encoder, finish, finish_bindings, target, OVERWRITE, 1.0);
    }
}

/// Must match `Finish` in `post.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    flash: [f32; 3],
    bloom_strength: f32,
    flash_center: [f32; 2],
    shoulder: f32,
    grain: f32,
    block: f32,
    lines: f32,
    line_gap: f32,
    unused: f32,
}

fn fullscreen(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bindings: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    weight: f64,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post"),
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
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bindings, &[]);
    pass.set_blend_constant(wgpu::Color {
        r: weight,
        g: weight,
        b: weight,
        a: weight,
    });
    pass.draw(0..3, 0..1);
}

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    fragment: &str,
    constants: &[(&str, f64)],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_fullscreen"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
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
