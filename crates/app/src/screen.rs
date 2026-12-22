//! A part of the interface without a window, for tests.

use eframe::egui::{
    self, Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, Rect, Ui, Vec2,
    ViewportCommand, ViewportEvent, ViewportId, accesskit, epaint::ClippedShape, pos2, vec2,
};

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
    /// What the window was told in the last frame.
    pub commands: Vec<ViewportCommand>,
    /// The last text that was copied.
    pub copied: Option<String>,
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
            commands: Vec::new(),
            copied: None,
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
        // Long enough for an animation, short enough for a click.
        self.time += 0.3;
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
            let button = Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(pos), button]);
        }
        self.frame(vec![Event::PointerGone]);
    }

    pub fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}

fn bounds(node: &accesskit::Node) -> Rect {
    let bounds = node.bounds().unwrap();
    Rect::from_min_max(
        pos2(bounds.x0 as f32, bounds.y0 as f32),
        pos2(bounds.x1 as f32, bounds.y1 as f32),
    )
}
