//! Texts and progress bar on top of the finished picture. They do not shake and do not feed the
//! bloom, so they stay sharp and readable in every frame.

use bytemuck::{Pod, Zeroable};
use sekans_config::{TextConfig, fill_count};
use sekans_sim::{FINALE_RESULT_AT, FRAMES_PER_SECOND, Finale, Outcome, Snapshot};

use crate::{
    FRAME_HEIGHT, FRAME_WIDTH, LIGHT_FORMAT, SafeArea,
    atlas::{Atlas, Full},
    style::{Bar, Paint, Style},
    text::{Face, Layout, Placed, Rect, Slot, Typesetter},
};

const SAFE: SafeArea = SafeArea::STANDARD;
/// Texts keep this distance from the sides of the frame.
const SIDE_MARGIN: f32 = 48.0;
const MIDDLE: f32 = FRAME_WIDTH as f32 / 2.0;
/// Half the width that is free on both sides of the middle where buttons cover the right side.
const NARROW: f32 = (FRAME_WIDTH - SAFE.right) as f32 - MIDDLE;

const fn wide(top: f32, bottom: f32) -> Rect {
    Rect {
        left: SIDE_MARGIN,
        top,
        right: FRAME_WIDTH as f32 - SIDE_MARGIN,
        bottom,
    }
}

const TITLE: Slot = Slot {
    face: Face::ExtraBold,
    size: 72.0,
    readable: 46.0,
    middle: 240.0,
    bounds: wide(SAFE.top as f32 + 2.0, 302.0),
};
const SUBTITLE: Slot = Slot {
    face: Face::SemiBold,
    size: 44.0,
    readable: 33.0,
    middle: 330.0,
    bounds: wide(306.0, 378.0),
};
const COUNTER: Slot = Slot {
    face: Face::ExtraBold,
    size: 64.0,
    readable: 40.0,
    middle: 1290.0,
    bounds: Rect {
        left: MIDDLE - NARROW,
        top: 1234.0,
        right: MIDDLE + NARROW,
        bottom: 1362.0,
    },
};
const RESULT: Slot = Slot {
    face: Face::ExtraBold,
    size: 156.0,
    readable: 130.0,
    middle: 800.0,
    bounds: wide(600.0, SAFE.right_from as f32),
};

const BAR_MIDDLE: [f32; 2] = [MIDDLE, 1390.0];
const BAR_SIZE: [f32; 2] = [700.0, 28.0];
const BAR_EDGE: f32 = 2.0;

/// The result fades in and rises a little, once.
const ENTRY_SECONDS: f32 = 0.3;
const ENTRY_RISE: f32 = 36.0;

const INITIAL_QUADS: usize = 512;

/// The texts as they are drawn, without anything of the graphics device.
pub(crate) struct Texts {
    typesetter: Typesetter,
    config: TextConfig,
    /// Goal in the headings and digits reserved in the counter.
    headings: Option<(u32, Headings)>,
    result: Option<((Outcome, u32), Option<Layout>)>,
}

struct Headings {
    title: Option<Layout>,
    subtitle: Option<Layout>,
    counter: Option<Layout>,
}

/// One text of a frame.
struct Block<'a> {
    glyphs: Vec<Placed>,
    font_size: f32,
    paint: &'a Paint,
    opacity: f32,
    /// Distance from the final place in whole pixels.
    drop: f32,
}

impl Texts {
    pub(crate) fn new() -> Self {
        Self {
            typesetter: Typesetter::new(),
            config: TextConfig {
                title: String::new(),
                subtitle: String::new(),
                counter_label: String::new(),
                goal_reached: String::new(),
                time_up: String::new(),
            },
            headings: None,
            result: None,
        }
    }

    pub(crate) fn set(&mut self, config: &TextConfig) {
        if self.config != *config {
            self.config = config.clone();
            self.headings = None;
            self.result = None;
        }
    }

    /// The title, or an empty text if none is drawn.
    pub(crate) fn title(&mut self, goal: u32) -> String {
        let text = fill_count(&self.config.title, goal);
        self.typesetter.drawable(&text, TITLE.face)
    }

    pub(crate) fn subtitle(&mut self, goal: u32) -> String {
        let text = fill_count(&self.config.subtitle, goal);
        self.typesetter.drawable(&text, SUBTITLE.face)
    }

    pub(crate) fn result(&mut self, outcome: Outcome, count: u32) -> String {
        let text = match outcome {
            Outcome::GoalReached => &self.config.goal_reached,
            Outcome::TimeUp => &self.config.time_up,
        };
        let text = fill_count(text, count);
        self.typesetter.drawable(&text, RESULT.face)
    }

    /// Everything that belongs in the frame. Texts are laid out only when they change; a new count
    /// just picks other digits.
    fn blocks<'a>(&mut self, snapshot: &Snapshot, style: &'a Style) -> Vec<Block<'a>> {
        let goal = snapshot.goal;
        if self.headings.as_ref().is_none_or(|(old, _)| *old != goal) {
            let (title, subtitle) = (self.title(goal), self.subtitle(goal));
            let label = self
                .typesetter
                .drawable(&self.config.counter_label, COUNTER.face);
            let digits = goal.max(1).ilog10() as usize + 1;
            let typesetter = &mut self.typesetter;
            let headings = Headings {
                title: typesetter.layout(&title, &TITLE),
                subtitle: typesetter.layout(&subtitle, &SUBTITLE),
                counter: typesetter.layout_counter(&label, &COUNTER, digits),
            };
            self.headings = Some((goal, headings));
        }
        // Already at the start of the finale, so that its glyphs can be drawn in advance.
        if let Some(Finale { outcome, count, .. }) = snapshot.finale
            && self
                .result
                .as_ref()
                .is_none_or(|(old, _)| *old != (outcome, count))
        {
            let text = self.result(outcome, count);
            let layout = self.typesetter.layout(&text, &RESULT);
            self.result = Some(((outcome, count), layout));
        }

        let still = |layout: &Layout, paint: &'a Paint| Block {
            glyphs: layout.glyphs.clone(),
            font_size: layout.font_size,
            paint,
            opacity: 1.0,
            drop: 0.0,
        };
        let mut blocks = Vec::new();
        if let Some((_, headings)) = &self.headings {
            blocks.extend(
                headings
                    .title
                    .as_ref()
                    .map(|text| still(text, &style.title)),
            );
            blocks.extend(
                headings
                    .subtitle
                    .as_ref()
                    .map(|text| still(text, &style.subtitle)),
            );
            blocks.extend(headings.counter.as_ref().map(|text| {
                let mut block = still(text, &style.counter);
                let digits = self.typesetter.counter_digits(text, snapshot.count);
                block.glyphs.extend(digits);
                block
            }));
        }
        if let (Some(progress), Some((_, Some(layout)))) =
            (snapshot.finale.and_then(entry), &self.result)
        {
            blocks.push(Block {
                opacity: progress,
                drop: (ENTRY_RISE * (1.0 - progress)).round(),
                ..still(layout, &style.result)
            });
        }
        blocks
    }
}

/// How far the result text has come in, or `None` before it appears.
fn entry(finale: Finale) -> Option<f32> {
    let time = finale.elapsed - FINALE_RESULT_AT;
    if time < 0.0 || time.is_nan() {
        return None;
    }
    // One frame ahead, so that there is something to see from the first moment.
    let left = 1.0 - (time + 1.0 / FRAMES_PER_SECOND as f32) / ENTRY_SECONDS;
    Some(1.0 - left.max(0.0).powi(3))
}

/// Must match `Quad` in `overlay.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
struct Quad {
    origin: [f32; 2],
    size: [f32; 2],
    detail: [f32; 2],
    kind: u32,
    /// Premultiplied linear light. Light without opacity is added to what lies below.
    color: [f32; 4],
}

impl Quad {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Uint32, 4 => Float32x4
    ];

    /// A box with round ends, grown by `margin` for the light around it.
    fn capsule(
        kind: u32,
        [x, y]: [f32; 2],
        [w, h]: [f32; 2],
        margin: f32,
        color: [f32; 4],
    ) -> Self {
        Self {
            origin: [x - margin, y - margin],
            size: [w + 2.0 * margin, h + 2.0 * margin],
            detail: [margin, w.min(h) / 2.0],
            kind,
            color,
        }
    }
}

const FILL: u32 = 0;
const OUTLINE: u32 = 1;
const HALO: u32 = 2;
const BOX: u32 = 3;
const BOX_LIGHT: u32 = 4;

/// Draws [`Texts`] and the bar into a transparent layer of the size of the frame.
pub(crate) struct Overlay {
    texts: Texts,
    atlas: Atlas,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    /// Kept only for its memory.
    quads: Vec<Quad>,
}

impl Overlay {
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
            texts: Texts::new(),
            atlas,
            pipeline,
            bindings,
            buffer: create_quad_buffer(device, INITIAL_QUADS),
            quads: Vec::new(),
        }
    }

    pub(crate) fn set_texts(&mut self, texts: &TextConfig) {
        self.texts.set(texts);
    }

    pub(crate) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        snapshot: &Snapshot,
        style: &Style,
    ) {
        // Old images are only dropped when the texture is full. If everything still does not fit
        // after that, the texts are far longer than allowed and the rest stays invisible.
        if self.collect(queue, snapshot, style).is_err() {
            self.atlas.clear();
            let _ = self.collect(queue, snapshot, style);
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.quads);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = create_quad_buffer(device, self.quads.len().next_power_of_two());
        }
        queue.write_buffer(&self.buffer, 0, bytes);
    }

    /// Replaces what `target` holds.
    pub(crate) fn draw(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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

    /// Fills `quads` from back to front.
    fn collect(
        &mut self,
        queue: &wgpu::Queue,
        snapshot: &Snapshot,
        style: &Style,
    ) -> Result<(), Full> {
        self.quads.clear();
        add_bar(snapshot, &style.bar, &mut self.quads);
        for block in self.texts.blocks(snapshot, style) {
            let (paint, opacity) = (block.paint, block.opacity);
            let start = self.quads.len();
            for glyph in &block.glyphs {
                let sprite = self
                    .atlas
                    .sprite(queue, &mut self.texts.typesetter, glyph.key)?;
                self.quads.extend(sprite.map(|sprite| Quad {
                    origin: [
                        (glyph.x + sprite.offset[0]) as f32,
                        (glyph.y + sprite.offset[1]) as f32 + block.drop,
                    ],
                    size: sprite.size.map(|side| side as f32),
                    detail: sprite.origin.map(|place| place as f32),
                    kind: HALO,
                    color: paint.halo.map(|channel| channel * opacity),
                }));
            }
            // All halos lie below all outlines, and those below all letters.
            let halos = start..self.quads.len();
            for (kind, color) in [(OUTLINE, paint.outline), (FILL, paint.fill)] {
                for index in halos.clone() {
                    self.quads.push(Quad {
                        kind,
                        color: color.map(|channel| channel * opacity),
                        ..self.quads[index]
                    });
                }
            }
            let shift = (paint.halo_drop * block.font_size).round();
            for quad in &mut self.quads[halos] {
                quad.origin[1] += shift;
            }
        }
        self.draw_ahead(queue, snapshot.finale)
    }

    /// Draws one glyph of the result per frame while the finale has not shown it yet. All at once
    /// they would take long enough to make the preview stutter.
    fn draw_ahead(&mut self, queue: &wgpu::Queue, finale: Option<Finale>) -> Result<(), Full> {
        let waiting = finale.is_some_and(|finale| entry(finale).is_none());
        if let Some((_, Some(layout))) = &self.texts.result
            && waiting
            && let Some(glyph) = layout.glyphs.iter().find(|g| !self.atlas.has(g.key))
        {
            let key = glyph.key;
            self.atlas.sprite(queue, &mut self.texts.typesetter, key)?;
        }
        Ok(())
    }
}

fn add_bar(snapshot: &Snapshot, bar: &Bar, quads: &mut Vec<Quad>) {
    if snapshot.goal == 0 {
        return;
    }
    let [width, height] = BAR_SIZE;
    let corner = [BAR_MIDDLE[0] - width / 2.0, BAR_MIDDLE[1] - height / 2.0];
    let inner = corner.map(|side| side + BAR_EDGE);
    let inner_size = BAR_SIZE.map(|side| side - 2.0 * BAR_EDGE);
    quads.push(Quad::capsule(BOX, corner, BAR_SIZE, 0.0, bar.edge));
    quads.push(Quad::capsule(BOX, inner, inner_size, 0.0, bar.track));

    let share = (f64::from(snapshot.count) / f64::from(snapshot.goal)).min(1.0) as f32;
    if share > 0.0 {
        // Never narrower than high, so that the ends stay round.
        let filled = [height + (width - height) * share, height];
        if bar.glow_reach > 0.0 {
            quads.push(Quad::capsule(
                BOX_LIGHT,
                corner,
                filled,
                bar.glow_reach,
                bar.glow,
            ));
        }
        quads.push(Quad::capsule(BOX, corner, filled, 0.0, bar.fill));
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

#[cfg(test)]
mod tests {
    use sekans_config::Look;

    use super::*;
    use crate::{Gpu, RenderError};

    fn gpu() -> Option<Gpu> {
        match Gpu::headless() {
            Ok(gpu) => Some(gpu),
            Err(RenderError::NoAdapter(error)) => {
                eprintln!("SKIPPED: no GPU adapter ({error})");
                None
            }
            Err(error) => panic!("{error}"),
        }
    }

    fn snapshot(count: u32, elapsed: Option<f32>) -> Snapshot {
        Snapshot {
            count,
            goal: 1000,
            finale: elapsed.map(|elapsed| Finale {
                outcome: Outcome::GoalReached,
                bursts: true,
                count,
                elapsed,
            }),
            ..Snapshot::default()
        }
    }

    /// Five texts of the greatest allowed length in which no letter repeats.
    fn worst() -> TextConfig {
        let letters: String = "ABCÇDEFGĞHIİJKLMNOÖPQRSŞTUÜVWXYZabcçdefgğhıijklmnoöpqrsştuüvw"
            .chars()
            .take(sekans_config::limits::TEXT_MAX_CHARS)
            .collect();
        TextConfig {
            title: letters.clone(),
            subtitle: letters.clone(),
            counter_label: letters.clone(),
            goal_reached: letters.clone(),
            time_up: letters,
        }
    }

    #[test]
    fn everything_lies_in_the_safe_area() {
        let bar = [
            BAR_MIDDLE[0] - BAR_SIZE[0] / 2.0,
            BAR_MIDDLE[1] - BAR_SIZE[1] / 2.0,
            BAR_MIDDLE[0] + BAR_SIZE[0] / 2.0,
            BAR_MIDDLE[1] + BAR_SIZE[1] / 2.0,
        ];
        let bounds = |slot: Slot| {
            let Rect {
                left,
                top,
                right,
                bottom,
            } = slot.bounds;
            [left, top, right, bottom]
        };
        let slots = [TITLE, SUBTITLE, RESULT, COUNTER].map(bounds);
        for [left, top, right, bottom] in slots.into_iter().chain([bar]) {
            for (x, y) in [(left, top), (right - 1.0, bottom - 1.0), (right - 1.0, top)] {
                assert!(SAFE.contains(x as u32, y as u32), "({x}, {y})");
            }
        }
        // No text reaches into the place of another one.
        assert!(slots.windows(2).all(|pair| pair[0][3] <= pair[1][1]));
        assert!(COUNTER.bounds.bottom <= bar[1]);

        // The entry of the result starts lower and still stays inside.
        let mut texts = Texts::new();
        for config in [TextConfig::default(), worst()] {
            texts.set(&config);
            texts.blocks(
                &snapshot(1000, Some(FINALE_RESULT_AT)),
                &Style::of(Look::Neon),
            );
            let layout = texts.result.clone().unwrap().1.unwrap();
            assert!(layout.ink.bottom + ENTRY_RISE <= (FRAME_HEIGHT - SAFE.bottom) as f32);
            assert!(layout.ink.right <= RESULT.bounds.right + 0.1);
        }
    }

    #[test]
    fn the_result_enters_once_and_stays() {
        let at = |elapsed| {
            entry(Finale {
                outcome: Outcome::TimeUp,
                bursts: false,
                count: 1,
                elapsed,
            })
        };
        assert_eq!(at(FINALE_RESULT_AT - 0.01), None);
        let frames: Vec<f32> = (0..90)
            .map(|frame| at(FINALE_RESULT_AT + frame as f32 / 60.0).unwrap())
            .collect();
        assert!(frames[0] > 0.0 && frames[0] < 0.4, "{}", frames[0]);
        assert!(frames.is_sorted());
        assert_eq!(frames[18..], [1.0; 72]);
    }

    #[test]
    fn a_new_count_changes_only_the_digits() {
        let mut texts = Texts::new();
        texts.set(&TextConfig::default());
        let style = Style::of(Look::Neon);
        let mut frame = |count| {
            let blocks = texts.blocks(&snapshot(count, None), &style);
            assert_eq!(blocks.len(), 3);
            blocks
                .iter()
                .map(|block| block.glyphs.clone())
                .collect::<Vec<_>>()
        };
        let label = "Toplar:".len();
        let first = frame(9);
        for count in [10, 99, 100, 1000] {
            let next = frame(count);
            assert_eq!(next[..2], first[..2]);
            assert_eq!(next[2][..label], first[2][..label], "{count}");
            assert_eq!(next[2].len(), label + count.to_string().len());
        }
    }

    #[test]
    fn empty_texts_are_not_drawn() {
        let mut texts = Texts::new();
        let style = Style::of(Look::Normal);
        let finale = snapshot(5, Some(2.0));
        assert!(texts.blocks(&finale, &style).is_empty());
        texts.set(&TextConfig {
            subtitle: String::new(),
            goal_reached: "🎉".to_owned(),
            ..TextConfig::default()
        });
        assert_eq!(texts.blocks(&finale, &style).len(), 2);
    }

    #[test]
    fn the_result_is_drawn_before_it_appears() {
        let Some(gpu) = gpu() else { return };
        let mut overlay = Overlay::new(&gpu.device, &gpu.queue);
        overlay.set_texts(&TextConfig::default());
        let style = Style::of(Look::Neon);
        for frame in 0..90 {
            let finale = snapshot(1000, Some(frame as f32 / 60.0));
            overlay.upload(&gpu.device, &gpu.queue, &finale, &style);
        }
        let (_, layout) = overlay.texts.result.clone().unwrap();
        let glyphs = layout.unwrap().glyphs;
        assert!(glyphs.len() > 10);
        assert!(glyphs.iter().all(|glyph| overlay.atlas.has(glyph.key)));
    }

    #[test]
    fn the_longest_texts_fit_into_the_glyph_texture() {
        let Some(gpu) = gpu() else { return };
        let mut overlay = Overlay::new(&gpu.device, &gpu.queue);
        overlay.set_texts(&worst());
        let style = Style::of(Look::Neon);
        let finale = snapshot(1000, Some(2.0));
        overlay.collect(&gpu.queue, &finale, &style).unwrap();
        let before = overlay.quads.len();

        // A full texture starts over without losing a letter.
        overlay.set_texts(&TextConfig::default());
        overlay.atlas.fill_up();
        assert!(overlay.collect(&gpu.queue, &finale, &style).is_err());
        overlay.upload(&gpu.device, &gpu.queue, &finale, &style);
        let mut texts = Texts::new();
        texts.set(&TextConfig::default());
        let expected = texts
            .blocks(&finale, &style)
            .iter()
            .map(|block| block.glyphs.len())
            .sum::<usize>();
        assert!(before > expected);
        let letters = overlay
            .quads
            .iter()
            .filter(|quad| quad.kind == FILL)
            .count();
        // Spaces have no picture.
        assert_eq!(letters, expected - 3 - 5 - 1);
    }
}
