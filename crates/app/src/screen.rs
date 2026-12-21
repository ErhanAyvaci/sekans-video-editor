//! A part of the interface without a window, for tests.

use eframe::egui::{
    self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Ui, accesskit, pos2, vec2,
};

use crate::theme;

/// Draws `state` with `draw`. Every frame is described by its accessibility tree.
pub struct Screen<T> {
    pub state: T,
    draw: fn(&mut T, &mut Ui),
    ctx: egui::Context,
    nodes: Vec<accesskit::Node>,
    time: f64,
}

impl<T> Screen<T> {
    pub fn new(state: T, draw: fn(&mut T, &mut Ui)) -> Self {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.enable_accesskit();
        let mut screen = Self {
            state,
            draw,
            ctx,
            nodes: Vec::new(),
            time: 0.0,
        };
        screen.frame(vec![]);
        screen.frame(vec![]);
        screen
    }

    pub fn frame(&mut self, events: Vec<Event>) {
        // Long enough for an animation, short enough for a click.
        self.time += 0.3;
        let input = egui::RawInput {
            // High enough to show all groups at once.
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(360.0, 6000.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (state, draw) = (&mut self.state, self.draw);
        let mut output = self.ctx.run_ui(input, |ui| draw(state, ui));
        let update = output.platform_output.accesskit_update.take().unwrap();
        self.nodes = update.nodes.into_iter().map(|(_, node)| node).collect();
        output.drop_without_applying_deltas();
    }

    fn find(&self, text: &str) -> Option<&accesskit::Node> {
        self.nodes
            .iter()
            .find(|node| node.label() == Some(text) || node.value() == Some(text))
    }

    pub fn shows(&self, text: &str) -> bool {
        self.find(text).is_some()
    }

    pub fn is_disabled(&self, text: &str) -> bool {
        self.find(text).expect(text).is_disabled()
    }

    pub fn click(&mut self, text: &str) {
        self.click_at(center(self.find(text).expect(text)));
    }

    /// Middle of the only text field.
    pub fn center_of_text_field(&self) -> Pos2 {
        let field = self
            .nodes
            .iter()
            .find(|node| node.role() == accesskit::Role::TextInput);
        center(field.unwrap())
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

fn center(node: &accesskit::Node) -> Pos2 {
    let bounds = node.bounds().unwrap();
    pos2(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    )
}
