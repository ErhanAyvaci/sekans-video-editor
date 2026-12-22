//! Moves texts with the mouse, right on the picture.

use std::time::Duration;

use eframe::egui::{
    self, CursorIcon, Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Role, Sense,
    StrokeKind, Vec2, WidgetInfo, pos2, vec2,
};
use sekans_project::{Item, Point, TextLayer};
use sekans_render::{FRAME_HEIGHT, FRAME_WIDTH};

use super::{desk::Desk, live::Live, stage::TextPlace, timeline::text_name};
use crate::theme;

const HELP: &str = "Sürükleyerek taşı.";
/// Even a tiny text can be held by an area as wide and high as this.
const LEAST_AREA: f32 = 24.0;
/// Space between a text and its frame.
const FRAME_GAP: f32 = 3.0;
/// The mouse has to go this far, even when the button was down for so long that it is no click.
const SLACK: f32 = 3.0;
/// The middle of the picture catches a text that is closer than this many points, but never from
/// further away than this many pixels of the video. A point has many pixels in a small window.
const CATCH: f32 = 5.0;
const CATCH_PIXELS: f32 = 60.0;
/// A mouse with more points per second is on its way to another place, so nothing catches the
/// text.
const FAST: f32 = 300.0;
/// By then egui knows that the mouse stands still.
const REST: Duration = Duration::from_millis(120);

/// The middle of the picture.
const MIDDLE: Pos2 = pos2(FRAME_WIDTH as f32 / 2.0, FRAME_HEIGHT as f32 / 2.0);

#[derive(Default)]
pub struct Mover {
    held: Option<Held>,
    /// The text below the mouse.
    hovered: Option<u64>,
}

/// The text in the hand.
struct Held {
    /// As it was before.
    before: TextLayer,
    /// Where the mouse went down.
    origin: Pos2,
    /// The way from the middle of the text to that place, in pixels of the video.
    grip: Vec2,
    /// Whether the mouse has moved at all.
    is_moving: bool,
    /// Whether there is a step to undo.
    has_step: bool,
    /// Whether the text is caught by the middle, across and down.
    caught: [bool; 2],
}

/// Between the screen and the pixels of the video.
#[derive(Clone, Copy)]
struct Scale {
    picture: Rect,
    /// Points per pixel.
    factor: f32,
}

impl Scale {
    fn new(picture: Rect) -> Self {
        let factor = picture.width() / FRAME_WIDTH as f32;
        Self { picture, factor }
    }

    fn pixel(self, point: Pos2) -> Pos2 {
        ((point - self.picture.min) / self.factor).to_pos2()
    }

    fn point(self, pixel: Pos2) -> Pos2 {
        self.picture.min + pixel.to_vec2() * self.factor
    }

    fn area(self, pixels: Rect) -> Rect {
        Rect::from_min_max(self.point(pixels.min), self.point(pixels.max))
    }
}

impl Mover {
    pub fn is_dragging(&self) -> bool {
        self.held.is_some()
    }

    /// Selects and moves. Call it before the picture is painted, so that the picture is never
    /// behind the mouse. `stage` is everything around the `picture`.
    pub fn update(
        &mut self,
        ui: &egui::Ui,
        desk: &mut Desk,
        live: &mut Live,
        stage: Rect,
        picture: Rect,
    ) {
        self.hovered = None;
        if !ui.is_enabled() || !picture.is_positive() {
            self.held = None;
            return;
        }
        let scale = Scale::new(picture);
        let selected = desk.selected();
        let ground = ui.interact(stage, Id::unique("stage ground"), Sense::CLICK);
        if ground.clicked() && matches!(selected, Item::Text(_)) {
            desk.select(Item::Project);
        }
        let mut places = live.text_places(desk);
        // What comes last is in front of the others for the mouse.
        places.sort_by_key(|place| selected == Item::Text(place.id));
        for place in &places {
            self.text(ui, desk, place, stage, scale);
        }
        self.follow(ui, desk, &places, scale);
        if desk.selected() != selected {
            // The settings on the left were already drawn.
            ui.ctx().request_repaint();
        }
    }

    fn text(
        &mut self,
        ui: &egui::Ui,
        desk: &mut Desk,
        place: &TextPlace,
        stage: Rect,
        scale: Scale,
    ) {
        let Some(text) = desk.project().text(place.id) else {
            return;
        };
        let item = Item::Text(place.id);
        let is_selected = desk.selected() == item;
        let area = holding_area(scale.area(place.bounds), stage);
        // Without a stop for the Tab key: the timeline has one, and the settings have numbers.
        let sense = Sense::CLICK | Sense::DRAG;
        let response = ui
            .interact(area, Id::unique(("stage text", place.id)), sense)
            .on_hover_cursor(CursorIcon::Grab)
            .on_hover_text(HELP);
        response.widget_info(|| {
            let name = format!("Yazı: {}", text_name(text));
            WidgetInfo::selected(Role::Button, true, is_selected, name)
        });
        if response.hovered() {
            self.hovered = Some(place.id);
        }
        let is_pressed = ui.input(|input| input.pointer.primary_pressed());
        if is_pressed && response.is_pointer_button_down_on() && desk.playback.is_playing() {
            desk.playback.pause();
            ui.ctx().request_repaint();
        }
        let origin = ui.input(|input| input.pointer.press_origin());
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = origin
            && let Some(before) = desk.project().text(place.id).cloned()
        {
            self.held = Some(Held {
                before,
                origin,
                grip: scale.pixel(origin) - place.center,
                is_moving: false,
                has_step: false,
                caught: [false; 2],
            });
            desk.playback.pause();
            desk.select(item);
        } else if response.clicked() {
            desk.select(item);
        }
    }

    fn follow(&mut self, ui: &egui::Ui, desk: &mut Desk, places: &[TextPlace], scale: Scale) {
        let Some(mut held) = self.held.take() else {
            return;
        };
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            held.cancel(desk);
            ui.ctx().request_repaint();
            return;
        }
        let place = places.iter().find(|place| place.id == held.before.id);
        let pointer = ui.input(|input| input.pointer.interact_pos());
        if let Some(place) = place
            && let Some(pointer) = pointer
        {
            let speed = ui.input(|input| input.pointer.velocity().length());
            if held.follow(desk, place, pointer, speed, scale) {
                // The numbers on the left were already drawn.
                ui.ctx().request_repaint();
            }
            if speed > FAST {
                // It may come to rest where it is to be caught.
                ui.ctx().request_repaint_after(REST);
            }
        }
        // A window in the background may never hear that the button was released.
        let is_held = ui.input(|input| {
            let is_left = input.events.contains(&Event::WindowFocused(false));
            input.pointer.primary_down() && !is_left
        });
        if is_held && place.is_some() {
            ui.set_cursor_icon(CursorIcon::Grabbing);
            self.held = Some(held);
        } else {
            held.finish(desk);
        }
    }

    /// Frames and guides. They are only on the screen, not in the video.
    pub fn paint(&self, ui: &egui::Ui, desk: &Desk, live: &mut Live, picture: Rect) {
        let selected = match desk.selected() {
            Item::Text(id) => Some(id),
            _ => None,
        };
        if selected.is_none() && self.hovered.is_none() {
            return;
        }
        let scale = Scale::new(picture);
        let painter = ui.painter();
        for place in live.text_places(desk) {
            let is_selected = selected == Some(place.id);
            if !is_selected && self.hovered != Some(place.id) {
                continue;
            }
            let frame = scale.area(place.bounds).expand(FRAME_GAP);
            if let Some(held) = self.held.as_ref().filter(|_| is_selected) {
                guides(painter, scale, frame, held.caught);
            }
            let width = if is_selected { 2.0 } else { 1.0 };
            for stroke in theme::over_picture(width, is_selected) {
                painter.rect_stroke(frame, 4.0, stroke, StrokeKind::Middle);
            }
        }
    }
}

/// Lines through the middle of the picture, across and down, that caught the text. They leave its
/// letters readable.
fn guides(painter: &egui::Painter, scale: Scale, text: Rect, caught: [bool; 2]) {
    let picture = scale.picture;
    let middle = scale.point(MIDDLE);
    for stroke in theme::over_picture(2.0, true) {
        if caught[0] {
            painter.vline(middle.x, picture.top()..=text.top(), stroke);
            painter.vline(middle.x, text.bottom()..=picture.bottom(), stroke);
        }
        if caught[1] {
            painter.hline(picture.left()..=text.left(), middle.y, stroke);
            painter.hline(text.right()..=picture.right(), middle.y, stroke);
        }
    }
}

impl Held {
    /// The mouse is at `pointer`. Returns whether that moved the text.
    fn follow(
        &mut self,
        desk: &mut Desk,
        place: &TextPlace,
        pointer: Pos2,
        speed: f32,
        scale: Scale,
    ) -> bool {
        self.is_moving |= pointer.distance(self.origin) >= SLACK;
        if !self.is_moving {
            return false;
        }
        let catch = if speed > FAST {
            0.0
        } else {
            (CATCH / scale.factor).min(CATCH_PIXELS)
        };
        let wanted = scale.pixel(pointer) - self.grip;
        let (center, caught) = destination(wanted, place.reach, catch);
        let is_new = self.caught != caught;
        self.caught = caught;
        let center = Point {
            x: center.x,
            y: center.y,
        };
        let id = self.before.id;
        let Some(now) = desk.project().text(id).filter(|now| now.center != center) else {
            return is_new;
        };
        let text = TextLayer {
            center,
            ..now.clone()
        };
        let key = format!("stage text {id}");
        let done = desk.drag(&key, |project| project.replace_text(text));
        self.has_step |= done.is_some();
        true
    }

    /// The mouse was released.
    fn finish(self, desk: &mut Desk) {
        if desk.project().text(self.before.id) == Some(&self.before) {
            // It came back, so there is nothing to undo later.
            self.cancel(desk);
        } else {
            desk.end_drag();
        }
    }

    /// Puts the text back.
    fn cancel(self, desk: &mut Desk) {
        if self.has_step {
            desk.undo();
        }
        desk.end_drag();
    }
}

/// Where the mouse can take hold of a text.
fn holding_area(text: Rect, stage: Rect) -> Rect {
    let size = text.expand(FRAME_GAP).size().max(Vec2::splat(LEAST_AREA));
    let area = Rect::from_center_size(text.center(), size);
    // A tiny text at the edge must not lose half of it.
    let inside = |least: f32, most: f32, start: f32, end: f32| {
        (least - start).max(0.0) + (most - end).min(0.0)
    };
    area.translate(vec2(
        inside(stage.left(), stage.right(), area.left(), area.right()),
        inside(stage.top(), stage.bottom(), area.top(), area.bottom()),
    ))
}

/// The nearest place where the text is seen completely, and whether the middle of the picture
/// caught it from up to `catch` pixels away.
fn destination(wanted: Pos2, reach: Rect, catch: f32) -> (Pos2, [bool; 2]) {
    let axis = |wanted: f32, least: f32, most: f32, middle: f32| {
        // A text as wide as the picture is always in the middle; that is no news.
        let can_move = least < middle && middle < most;
        if can_move && (wanted - middle).abs() <= catch {
            (middle, true)
        } else {
            (wanted.min(most).max(least).round(), false)
        }
    };
    let (x, is_across) = axis(wanted.x, reach.left(), reach.right(), MIDDLE.x);
    let (y, is_down) = axis(wanted.y, reach.top(), reach.bottom(), MIDDLE.y);
    (pos2(x, y), [is_across, is_down])
}

#[cfg(test)]
mod tests {
    use sekans_project::Project;

    use super::*;

    #[test]
    fn a_fast_mouse_passes_the_middle_without_a_stop() {
        let mut project = Project::new("");
        let id = project.add_text(TextLayer::new("a", 0, 60)).unwrap();
        let before = project.text(id).unwrap().clone();
        let mut desk = Desk::new(project);
        let scale = Scale::new(Rect::from_min_size(Pos2::ZERO, vec2(270.0, 480.0)));
        let mut held = Held {
            before,
            origin: scale.point(MIDDLE),
            grip: Vec2::ZERO,
            is_moving: true,
            has_step: false,
            caught: [false; 2],
        };
        let place = TextPlace {
            id,
            bounds: Rect::from_center_size(MIDDLE, vec2(100.0, 100.0)),
            center: MIDDLE,
            reach: Rect::from_min_max(pos2(100.0, 100.0), pos2(980.0, 1820.0)),
        };
        let pointer = scale.point(MIDDLE + vec2(12.0, 40.0));
        for (speed, x, caught) in [(2.0 * FAST, 552.0, false), (FAST / 2.0, 540.0, true)] {
            held.follow(&mut desk, &place, pointer, speed, scale);
            assert_eq!(desk.project().text(id).unwrap().center.x, x);
            assert_eq!(held.caught, [caught, false]);
        }
    }

    #[test]
    fn a_text_as_wide_as_the_picture_is_not_caught() {
        let reach = Rect::from_min_max(pos2(540.0, 100.0), pos2(540.0, 1820.0));
        let (center, caught) = destination(pos2(541.0, 700.4), reach, 20.0);
        assert_eq!((center, caught), (pos2(540.0, 700.0), [false; 2]));
    }
}
