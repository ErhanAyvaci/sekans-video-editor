//! A part of the interface without a window, for tests.

use std::{fs::File, path::Path, time::Duration};

use eframe::egui::{
    self, Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, Rect, Ui, Vec2,
    ViewportCommand, ViewportEvent, ViewportId, accesskit, epaint::ClippedShape, pos2, vec2,
};

use eframe::{
    egui::epaint::{ImageDelta, TextureId},
    egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor},
    wgpu,
};
use sekans_render::Gpu;

use crate::theme;

/// Draws `state` with `draw`. Every frame is described by its accessibility tree.
pub struct Screen<T> {
    pub state: T,
    draw: fn(&mut T, &mut Ui),
    size: Vec2,
    focus: Option<accesskit::NodeId>,
    ctx: egui::Context,
    nodes: Vec<(accesskit::NodeId, accesskit::Node)>,
    shapes: Vec<ClippedShape>,
    time: f64,
    /// Seconds between two frames.
    pace: f64,
    /// What the window was told in the last frame.
    pub commands: Vec<ViewportCommand>,
    /// How long the last frame may stay.
    pub repaint_after: Duration,
    /// The last text that was copied.
    pub copied: Option<String>,
    /// The only texture that does not come from the interface itself, for pictures.
    pub native: Option<wgpu::TextureView>,
}

impl<T> Screen<T> {
    pub fn new(state: T, draw: fn(&mut T, &mut Ui)) -> Self {
        Self::with_width(360.0, state, draw)
    }

    pub fn with_width(width: f32, state: T, draw: fn(&mut T, &mut Ui)) -> Self {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.enable_accesskit();
        let mut screen = Self {
            state,
            draw,
            // High enough to show all groups at once.
            size: vec2(width, 6000.0),
            focus: None,
            ctx,
            nodes: Vec::new(),
            shapes: Vec::new(),
            time: 0.0,
            // Long enough for an animation, short enough for a click.
            pace: 0.3,
            commands: Vec::new(),
            repaint_after: Duration::ZERO,
            copied: None,
            native: None,
        };
        screen.frame(vec![]);
        screen.frame(vec![]);
        screen
    }

    /// Makes the screen smaller or larger, like a window.
    pub fn set_height(&mut self, height: f32) {
        self.size.y = height;
        self.frame(vec![]);
        self.frame(vec![]);
    }

    pub fn frame(&mut self, events: Vec<Event>) {
        self.frame_with(events, vec![]);
    }

    /// Uses the close button of the window.
    pub fn close(&mut self) {
        self.frame_with(vec![], vec![ViewportEvent::Close]);
    }

    fn frame_with(&mut self, events: Vec<Event>, window: Vec<ViewportEvent>) {
        self.time += self.pace;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().events = window;
        let (state, draw) = (&mut self.state, self.draw);
        let mut output = self.ctx.run_ui(input, |ui| draw(state, ui));
        let update = output.platform_output.accesskit_update.take().unwrap();
        self.focus = Some(update.focus);
        self.nodes = update.nodes;
        for command in &output.platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                self.copied = Some(text.clone());
            }
        }
        let window = output.viewport_output.remove(&ViewportId::ROOT);
        self.repaint_after = window
            .as_ref()
            .map_or(Duration::MAX, |window| window.repaint_delay);
        self.commands = window.map_or(Vec::new(), |window| window.commands);
        self.shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
    }

    fn find(&self, text: &str) -> Option<&accesskit::Node> {
        self.nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.label() == Some(text) || node.value() == Some(text))
    }

    pub fn shows(&self, text: &str) -> bool {
        self.find(text).is_some()
    }

    pub fn is_disabled(&self, text: &str) -> bool {
        self.find(text).expect(text).is_disabled()
    }

    /// Where the widget with the keyboard is.
    pub fn focused(&self) -> Option<Rect> {
        let mut nodes = self.nodes.iter();
        let (_, node) = nodes.find(|(id, _)| Some(*id) == self.focus)?;
        node.bounds().map(|_| bounds(node))
    }

    /// What was painted in the last frame.
    pub fn shapes(&self) -> &[ClippedShape] {
        &self.shapes
    }

    /// Saves the upper `height` points of the last frame as a PNG file.
    pub fn save_picture(&self, gpu: &Gpu, height: f32, path: &Path) {
        // Every row in the buffer has a multiple of 256 bytes; what is too much is cut off again.
        let shown = self.size.x as u32;
        let width = shown.next_multiple_of(64);
        let height = height as u32;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let (device, queue) = (&gpu.device, &gpu.queue);

        let mut renderer = Renderer::new(device, format, RendererOptions::default());
        let letters = self.ctx.fonts(|fonts| fonts.image());
        let letters = ImageDelta::full(letters, egui::TextureOptions::LINEAR);
        renderer.update_texture(device, queue, TextureId::default(), &letters);
        if let Some(native) = &self.native {
            renderer.register_native_texture(device, native, wgpu::FilterMode::Linear);
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(width * height * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let screen = ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: 1.0,
        };
        let shapes = self.ctx.tessellate(self.shapes.clone(), 1.0);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.update_buffers(device, queue, &mut encoder, &shapes, &screen);
        let ground = egui::Rgba::from(theme::GROUND).to_srgba_unmultiplied();
        let [r, g, b, _] = ground.map(|part| f64::from(part) / 255.0);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, &shapes, &screen);
        drop(pass);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        };
        let copy = wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout,
        };
        encoder.copy_texture_to_buffer(target.as_image_copy(), copy, size);
        queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();

        let mut png = png::Encoder::new(File::create(path).unwrap(), shown, height);
        png.set_color(png::ColorType::Rgba);
        let mut png = png.write_header().unwrap();
        let pixels = buffer.get_mapped_range(..).unwrap();
        let rows = pixels.chunks((width * 4) as usize);
        let pixels: Vec<_> = rows
            .flat_map(|row| &row[..(shown * 4) as usize])
            .copied()
            .collect();
        png.write_image_data(&pixels).unwrap();
    }

    pub fn bounds(&self, text: &str) -> Rect {
        bounds(self.find(text).expect(text))
    }

    /// Where all widgets of one kind are, from top to bottom.
    pub fn all_bounds(&self, role: accesskit::Role) -> Vec<Rect> {
        let nodes = self.nodes.iter().map(|(_, node)| node);
        let nodes = nodes.filter(|node| node.role() == role);
        let mut all: Vec<_> = nodes.map(bounds).collect();
        all.sort_by(|a, b| a.top().total_cmp(&b.top()));
        all
    }

    pub fn click(&mut self, text: &str) {
        self.click_at(self.bounds(text).center());
    }

    /// Middle of the only text field.
    pub fn center_of_text_field(&self) -> Pos2 {
        let field = self
            .nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.role() == accesskit::Role::TextInput);
        bounds(field.unwrap()).center()
    }

    pub fn click_at(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![Event::PointerMoved(pos), button(pos, pressed)]);
        }
        self.frame(vec![Event::PointerGone]);
    }

    /// Two clicks as fast as a person makes them, with frames in between that may change something.
    pub fn double_click_at(&mut self, pos: Pos2) {
        let usual = std::mem::replace(&mut self.pace, 0.03);
        self.frame(vec![Event::PointerMoved(pos)]);
        for _ in 0..2 {
            self.frame(vec![button(pos, true)]);
            self.frame(vec![button(pos, false)]);
            self.frame(vec![]);
            self.frame(vec![]);
        }
        self.pace = usual;
        self.frame(vec![Event::PointerGone]);
    }

    /// Holds the mouse button from one place to another. Look at the screen in between with
    /// [`hold`](Self::hold) and [`release`](Self::release).
    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.hold(from, to);
        self.release(to);
    }

    pub fn hold(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from), button(from, true)]);
        for part in [0.5, 1.0] {
            self.frame(vec![Event::PointerMoved(from.lerp(to, part))]);
        }
        self.frame(vec![]);
    }

    pub fn release(&mut self, pos: Pos2) {
        self.frame(vec![button(pos, false)]);
        self.frame(vec![Event::PointerGone]);
    }

    pub fn press(&mut self, key: Key) {
        self.press_with(Modifiers::NONE, key);
    }

    pub fn press_with(&mut self, modifiers: Modifiers, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }

    /// Names and places of everything that can be operated.
    pub fn controls(&self) -> Vec<(String, Rect)> {
        let nodes = self.nodes.iter().map(|(_, node)| node);
        let nodes = nodes.filter(|node| node.supports_action(accesskit::Action::Click));
        nodes
            .map(|node| {
                let name = node.label().or(node.value()).unwrap_or_default();
                (name.to_owned(), bounds(node))
            })
            .collect()
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn bounds(node: &accesskit::Node) -> Rect {
    let bounds = node.bounds().unwrap();
    Rect::from_min_max(
        pos2(bounds.x0 as f32, bounds.y0 as f32),
        pos2(bounds.x1 as f32, bounds.y1 as f32),
    )
}
