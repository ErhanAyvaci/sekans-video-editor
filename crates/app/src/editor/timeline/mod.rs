//! The tracks with all clips, texts and sounds, and the playhead above them.

mod gesture;
mod ruler;
mod tracks;
mod view;

use eframe::egui::{
    self, Align2, CursorIcon, EventFilter, Id, Key, Modifiers, Rect, Response, Role, Sense, Stroke,
    StrokeKind, TextStyle, TextWrapMode, WidgetInfo, WidgetText, pos2, scroll_area::ScrollSource,
    vec2,
};
use sekans_project::{Clip, Item, Project, SoundKind, Source, TextLayer};

use super::{desk::Desk, time};
use crate::theme;
use gesture::{Gesture, Grip, drop_place};
use tracks::{Placed, Track, Tracks};
use view::View;

/// Column of the track names.
const NAMES: f32 = 68.0;
const RULER: f32 = 20.0;
/// Height of the bar that scrolls sideways, and the space above it.
const BAR: f32 = 8.0;
const BAR_GAP: f32 = 4.0;
/// Widest part of an item that is taken for its edge.
const EDGE: f32 = 8.0;
/// Items closer than this many points to something are caught.
const REACH: f32 = 8.0;
/// No item is drawn narrower, so that it can always be seen and clicked.
const NARROWEST: f32 = 4.0;
/// Speed of scrolling while the mouse drags something out of view: points per second for every
/// point outside, up to [`FASTEST`] points outside.
const DRAG_SPEED: f32 = 12.0;
const FASTEST: f32 = 80.0;
/// Part at the edge of the rows that fades out when there are more, lower than a row.
const FADE: f32 = 12.0;
/// One click on a zoom button.
const ZOOM: f32 = 1.5;

pub struct Timeline {
    view: View,
    gesture: Option<Gesture>,
    /// Whether an item or the ruler has the keyboard; then the arrow keys move the playhead.
    has_keyboard: bool,
    /// Playhead in the last frame, to follow it only when it moves.
    playhead: u64,
}

impl Timeline {
    pub fn new() -> Self {
        Self {
            view: View::new(),
            gesture: None,
            has_keyboard: false,
            playhead: 0,
        }
    }

    pub fn has_keyboard(&self) -> bool {
        self.has_keyboard
    }

    pub fn is_dragging(&self) -> bool {
        self.gesture.is_some()
    }

    /// Shows the whole project.
    pub fn fit(&mut self) {
        self.view.fit();
    }

    pub fn zoom_buttons(&mut self, ui: &mut egui::Ui, desk: &Desk) {
        let size = vec2(theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let mut zoom = |ui: &mut egui::Ui, sign: &str, name: &str, factor: f32| {
            let button = ui.add(egui::Button::new(sign).min_size(size));
            button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
            let button = button.on_hover_text(format!("{name} (Ctrl + fare tekerleği)."));
            if button.clicked() {
                self.view.reveal(desk.playback.frame());
                let x = self.view.x(desk.playback.frame() as f64);
                self.view.zoom(factor, x);
            }
        };
        zoom(ui, "−", "Uzaklaştır", 1.0 / ZOOM);
        zoom(ui, "+", "Yakınlaştır", ZOOM);
        let fit = ui
            .button("Sığdır")
            .on_hover_text("Çizelgenin tamamını gösterir.");
        if fit.clicked() {
            self.fit();
        }
    }

    /// Fills the rest of the space.
    pub fn show(&mut self, ui: &mut egui::Ui, desk: &mut Desk) {
        let (body, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let times = body.with_min_x((body.left() + NAMES).min(body.right()));
        let ruler = times.with_max_y(times.top() + RULER);
        let bar = times.with_min_y(times.bottom() - BAR);
        let rows = Rect::from_x_y_ranges(
            body.x_range(),
            ruler.bottom() + BAR_GAP..=(bar.top() - BAR_GAP).max(ruler.bottom() + BAR_GAP),
        );

        self.has_keyboard = false;
        self.follow_gesture(ui, desk, times);
        self.view
            .update(times.width(), end(desk.project()), self.gesture.is_some());
        let playhead = desk.playback.frame();
        if self.playhead != playhead && self.gesture.is_none() {
            self.view.reveal(playhead);
        }

        self.ruler(ui, desk, ruler);
        let is_too_high = self.rows(ui, desk, rows, times);
        self.wheel(ui, body, times, is_too_high);
        self.bar(ui, bar);
        self.lines(ui, desk, times.with_max_y(rows.bottom()), ruler);
        self.playhead = desk.playback.frame();
    }

    /// Frame of the timeline at a place on the screen.
    fn frame_at(&self, times: Rect, x: f32) -> f64 {
        self.view.frame(x - times.left())
    }

    fn follow_gesture(&mut self, ui: &egui::Ui, desk: &mut Desk, times: Rect) {
        let Some(mut gesture) = self.gesture.take() else {
            return;
        };
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            gesture.cancel(desk);
            return;
        }
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            self.follow_out_of_view(ui, times, pointer.x);
            let reach = f64::from(REACH / self.view.scale());
            let pointer = self.frame_at(times, pointer.x);
            gesture.follow(desk, pointer, reach);
        }
        if ui.input(|input| input.pointer.primary_down()) {
            ui.set_cursor_icon(if gesture.is_moving_clip() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::ResizeHorizontal
            });
            self.gesture = Some(gesture);
        } else {
            gesture.finish(desk);
        }
    }

    /// Scrolls while the mouse drags something beyond the edges.
    fn follow_out_of_view(&mut self, ui: &egui::Ui, times: Rect, x: f32) {
        let outside = x - x.clamp(times.left(), times.right());
        if outside != 0.0 {
            let time = ui.input(|input| input.stable_dt).min(0.1);
            let speed = DRAG_SPEED * outside.clamp(-FASTEST, FASTEST);
            self.view.scroll(speed * time);
            ui.ctx().request_repaint();
        }
    }

    /// The arrow keys belong to the playhead, not to the way from widget to widget.
    fn keep_arrows(&mut self, ui: &egui::Ui, response: &Response) {
        if response.has_focus() {
            self.has_keyboard = true;
            let filter = EventFilter {
                horizontal_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
        }
    }

    fn ruler(&mut self, ui: &mut egui::Ui, desk: &mut Desk, area: Rect) {
        let id = Id::unique("timeline ruler");
        let response = ui
            .interact(area, id, Sense::click_and_drag())
            .on_hover_text("Oynatma imlecini taşımak için tıkla veya sürükle.");
        let frame = desk.playback.frame();
        response.widget_info(|| {
            WidgetInfo::slider(ui.is_enabled(), frame as f64 / 60.0, "Oynatma imleci")
        });
        self.keep_arrows(ui, &response);
        if (response.is_pointer_button_down_on() || response.clicked())
            && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
        {
            self.follow_out_of_view(ui, area, pointer.x);
            desk.seek(self.frame_at(area, pointer.x).round().max(0.0) as u64);
        }
        ruler::paint(ui, area, &self.view);
        if response.has_focus() {
            let stroke = ui.visuals().widgets.active.bg_stroke;
            ui.painter()
                .rect_stroke(area, 4.0, stroke, StrokeKind::Inside);
        }
    }

    /// Returns whether not all rows are visible at once.
    fn rows(&mut self, ui: &mut egui::Ui, desk: &mut Desk, area: Rect, times: Rect) -> bool {
        let tracks = Tracks::new(desk.project());
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        theme::fade_edges(&mut ui);
        ui.spacing_mut().scroll.fade.size = FADE;
        let shown = egui::ScrollArea::vertical()
            .auto_shrink(false)
            .scroll_source(ScrollSource::MOUSE_WHEEL)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut ui, |ui| {
                let size = vec2(ui.available_width(), tracks.height());
                let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                self.ground(ui, desk, &tracks, all, times);
                ui.shrink_clip_rect(Rect::from_x_y_ranges(times.x_range(), all.y_range()));
                let shift = match &self.gesture {
                    Some(gesture) => gesture.shift(desk.project()),
                    None => 0,
                };
                for placed in &tracks.items {
                    let is_clip = matches!(placed.item, Item::Clip(_));
                    let shift = if is_clip { shift as f64 } else { 0.0 };
                    let x = |frame: u64| times.left() + self.view.x(frame as f64 + shift);
                    let left = x(placed.frames.start);
                    let right = x(placed.frames.end).max(left + NARROWEST);
                    if right >= times.left() && left <= times.right() {
                        let y = all.top() + placed.y.start..=all.top() + placed.y.end;
                        // A thin line tells neighbors apart.
                        let place = Rect::from_x_y_ranges(left..=right - 1.0, y);
                        self.item(ui, desk, placed, place, times);
                    }
                }
                self.drop_mark(ui, desk, &tracks, all, times);
            });
        shown.content_size.y > shown.inner_rect.height() + 0.5
    }

    /// Names and empty rows. A click there moves the playhead and selects nothing.
    fn ground(&self, ui: &mut egui::Ui, desk: &mut Desk, tracks: &Tracks, all: Rect, times: Rect) {
        let behind = Rect::from_x_y_ranges(times.x_range(), ui.clip_rect().y_range());
        let ground = ui.interact(behind, Id::unique("timeline ground"), Sense::CLICK);
        if ground.clicked()
            && let Some(pointer) = ground.interact_pointer_pos()
        {
            desk.select(Item::Project);
            desk.seek(self.frame_at(times, pointer.x).round().max(0.0) as u64);
        }
        let font = TextStyle::Small.resolve(ui.style());
        let color = ui.visuals().weak_text_color();
        for (track, y) in Track::ALL.into_iter().zip(&tracks.tracks) {
            let y = all.top() + y.start..=all.top() + y.end;
            let row = Rect::from_x_y_ranges(times.x_range(), y);
            ui.painter().rect_filled(row, 4.0, theme::STAGE);
            // In line with the first row.
            let place = pos2(all.left(), row.top() + track.row() / 2.0);
            let left = Align2::LEFT_CENTER;
            ui.painter()
                .text(place, left, track.name(), font.clone(), color);
        }
    }

    fn item(
        &mut self,
        ui: &mut egui::Ui,
        desk: &mut Desk,
        placed: &Placed,
        place: Rect,
        times: Rect,
    ) {
        let item = placed.item;
        let (kind, number) = match item {
            Item::Project => return,
            Item::Clip(id) => ("clip", id),
            Item::Text(id) => ("text", id),
            Item::Sound(id) => ("sound", id),
        };
        let id = Id::unique(("timeline", kind, number));
        let (mut name, details) = describe(desk.project(), item);
        let is_missing = desk.missing_file(item).is_some();
        if is_missing {
            name = format!("Dosya bulunamadı: {name}");
        }
        let is_selected = desk.selected() == item;
        let body = ui.interact(place, id, Sense::click_and_drag());
        body.widget_info(|| {
            let name = format!("{}: {name}, {details}", kind_name(desk.project(), item));
            WidgetInfo::selected(Role::Button, ui.is_enabled(), is_selected, name)
        });
        self.keep_arrows(ui, &body);
        if body.gained_focus() {
            ui.scroll_to_rect(place, None);
        }
        let mut held = body
            .drag_started_by(egui::PointerButton::Primary)
            .then_some(Grip::Middle);

        // Never so wide that the middle cannot be held.
        let edge = EDGE.min(place.width() / 4.0);
        let mut is_edge_hovered = false;
        for (grip, area) in [
            (Grip::Start, place.with_max_x(place.left() + edge)),
            (Grip::End, place.with_min_x(place.right() - edge)),
        ] {
            let edge = ui.interact(area, id.with(grip as u8), Sense::DRAG);
            let edge = edge.on_hover_cursor(CursorIcon::ResizeHorizontal);
            is_edge_hovered |= edge.hovered();
            if edge.drag_started_by(egui::PointerButton::Primary) {
                held = Some(grip);
            }
        }
        if body.clicked() || body.gained_focus() || held.is_some() {
            desk.select(item);
        }
        if let Some(grip) = held
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            desk.playback.pause();
            let frame = self.frame_at(times, origin.x);
            self.gesture = Gesture::new(desk.project(), item, grip, frame);
        }

        let widgets = &ui.visuals().widgets;
        let is_hovered = body.hovered() || is_edge_hovered;
        let mut look = match (is_selected, is_hovered) {
            (true, _) => widgets.open,
            (false, true) => widgets.hovered,
            (false, false) => widgets.inactive,
        };
        // Blue means selected, whatever the item is.
        if !is_selected {
            look.weak_bg_fill = theme::item_fill(placed.track.color(), is_hovered);
        }
        if is_missing {
            let warning = ui.visuals().warn_fg_color;
            look.fg_stroke.color = warning;
            if !is_selected {
                look.bg_stroke.color = warning;
            }
        }
        let mut outline = look.bg_stroke;
        outline.width = if is_selected { 2.0 } else { 1.0 };
        if body.has_focus() {
            outline.color = egui::Color32::WHITE;
        }
        let round = 6.0_f32.min(place.width() / 3.0);
        let inside = StrokeKind::Inside;
        ui.painter()
            .rect(place, round, look.weak_bg_fill, outline, inside);
        if is_selected || is_hovered {
            grips(ui, place, look.text_color());
        }
        // The name stays readable while the start is out of view.
        let text = place
            .with_min_x(place.left().max(times.left()))
            .shrink2(vec2(10.0, 3.0));
        if text.width() > 14.0 {
            label(ui, text, &name, &details, look.text_color());
        }
    }

    /// Where the clip in the hand would be dropped, and the clip itself.
    fn drop_mark(&self, ui: &egui::Ui, desk: &Desk, tracks: &Tracks, all: Rect, times: Rect) {
        let Some(gesture) = self.gesture.as_ref().filter(|g| g.is_moving_clip()) else {
            return;
        };
        let Some(placed) = tracks.items.iter().find(|p| p.item == gesture.item()) else {
            return;
        };
        let x = |frame: f64| times.left() + self.view.x(frame);
        let y = all.top() + placed.y.start..=all.top() + placed.y.end;
        let moved = |frame: u64| x(frame as f64 + gesture.distance());
        let ghost = Rect::from_x_y_ranges(
            moved(placed.frames.start)..=moved(placed.frames.end),
            y.clone(),
        );
        let open = ui.visuals().widgets.open;
        let fill = open.weak_bg_fill.gamma_multiply(0.7);
        ui.painter()
            .rect(ghost, 6.0, fill, open.bg_stroke, StrokeKind::Inside);

        let project = desk.project();
        let place = drop_place(project, gesture.pointer);
        let frame = project
            .clip_starts()
            .nth(place)
            .map_or_else(|| project.duration(), |(start, _)| start);
        let stroke = Stroke::new(4.0, open.bg_stroke.color);
        ui.painter().vline(x(frame as f64), y, stroke);
    }

    /// Zooms with Ctrl; otherwise scrolls sideways, unless the rows need the wheel.
    fn wheel(&mut self, ui: &egui::Ui, body: Rect, times: Rect, is_too_high: bool) {
        if !ui.rect_contains_pointer(body) {
            return;
        }
        let (zoom, scroll, pointer) = ui.input(|input| {
            let pointer = input.pointer.hover_pos();
            (input.zoom_delta(), input.smooth_scroll_delta(), pointer)
        });
        if zoom != 1.0
            && let Some(pointer) = pointer
        {
            self.view.zoom(zoom, (pointer.x - times.left()).max(0.0));
            ui.ctx().request_repaint();
        }
        let sideways = scroll.x + if is_too_high { 0.0 } else { scroll.y };
        if sideways != 0.0 {
            self.view.scroll(-sideways);
            ui.ctx().request_repaint();
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui, area: Rect) {
        let Some((start, end)) = self.view.visible_share() else {
            return;
        };
        let x = |share: f32| area.left() + share * area.width();
        let handle = Rect::from_x_y_ranges(x(start)..=x(end).max(x(start) + 16.0), area.y_range());
        let response = ui.interact(handle, Id::unique("timeline bar"), Sense::DRAG);
        response.widget_info(|| {
            WidgetInfo::labeled(Role::ScrollBar, ui.is_enabled(), "Çizelgeyi kaydır")
        });
        let round = BAR / 2.0;
        ui.painter().rect_filled(area, round, theme::STAGE);
        let color = ui.style().interact(&response).bg_stroke.color;
        ui.painter().rect_filled(handle, round, color);
        let moved = response.drag_delta().x;
        if moved != 0.0 {
            self.view.scroll(moved / (end - start));
        }
    }

    /// The playhead, and where a dragged edge is caught.
    fn lines(&self, ui: &egui::Ui, desk: &Desk, area: Rect, ruler: Rect) {
        // Half of the handle may stick out to the left.
        let painter = ui.painter().with_clip_rect(area.expand2(vec2(6.0, 0.0)));
        let x = |frame: u64| area.left() + self.view.x(frame as f64);
        if let Some(frame) = self.gesture.as_ref().and_then(|gesture| gesture.caught) {
            let blue = ui.visuals().widgets.open.bg_stroke.color;
            painter.vline(x(frame), area.y_range(), Stroke::new(2.0, blue));
        }
        let (x, color) = (x(desk.playback.frame()), egui::Color32::WHITE);
        if !area.x_range().expand(1.0).contains(x) {
            return;
        }
        painter.vline(x, area.y_range(), Stroke::new(1.5, color));
        let (top, middle) = (ruler.top(), ruler.center().y);
        let handle = [
            (-6.0, top),
            (6.0, top),
            (6.0, middle),
            (0.0, middle + 6.0),
            (-6.0, middle),
        ];
        let handle = handle.map(|(side, y)| pos2(x + side, y)).to_vec();
        painter.add(egui::Shape::convex_polygon(handle, color, Stroke::NONE));
    }
}

/// Last frame of everything, also of what is longer than the video.
fn end(project: &Project) -> u64 {
    let texts = project.texts().iter().map(|text| text.frames().end);
    let sounds = project.sounds().iter().map(|sound| sound.frames().end);
    let layers = texts.chain(sounds).max().unwrap_or(0);
    project.duration().max(layers)
}

/// Name of the item and what else is worth knowing.
fn describe(project: &Project, item: Item) -> (String, String) {
    match item {
        Item::Project => Default::default(),
        Item::Clip(id) => project.clip(id).map_or_else(Default::default, |clip| {
            let mut details = time::format(clip.length());
            if clip.speed != 100 {
                details += &format!(" · {}", speed(clip.speed));
            }
            if clip.muted {
                details += " · sessiz";
            }
            (clip_name(clip), details)
        }),
        Item::Text(id) => project.text(id).map_or_else(Default::default, |text| {
            (text_name(text), time::format(text.length))
        }),
        Item::Sound(id) => project.sound(id).map_or_else(Default::default, |sound| {
            let frames = sound.frames();
            let length = time::format(frames.end - frames.start);
            (file_name(&sound.path), length)
        }),
    }
}

/// For screen readers, who do not see the tracks.
fn kind_name(project: &Project, item: Item) -> String {
    match item {
        Item::Project => String::new(),
        Item::Clip(id) => {
            let index = project.clips().iter().position(|clip| clip.id == id);
            format!("Klip {}", index.map_or(0, |index| index + 1))
        }
        Item::Text(_) => Track::Text.name().to_owned(),
        Item::Sound(id) => match project.sound(id).map(|sound| sound.kind) {
            Some(SoundKind::Voice) => Track::Voice.name().to_owned(),
            _ => Track::Music.name().to_owned(),
        },
    }
}

/// Percent as `0,5x`.
fn speed(percent: u32) -> String {
    let unit = crate::panel::unit::Unit::Times;
    unit.format(f64::from(percent) / 100.0)
}

/// The text in one line.
pub fn text_name(text: &TextLayer) -> String {
    text.text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clip_name(clip: &Clip) -> String {
    source_name(&clip.source)
}

pub fn source_name(source: &Source) -> String {
    match source {
        // The only game so far.
        Source::Simulation(_) => sekans_config::Field::BallMultiplier.label().to_owned(),
        Source::Video { path } => file_name(path),
    }
}

pub fn file_name(path: &str) -> String {
    let name = std::path::Path::new(path).file_name();
    name.map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The name, and the details below it when there is room for them.
fn label(ui: &egui::Ui, area: Rect, name: &str, details: &str, color: egui::Color32) {
    let line = |text: &str| {
        let text = WidgetText::from(egui::RichText::new(text).small());
        let truncate = Some(TextWrapMode::Truncate);
        text.into_galley(ui, truncate, area.width(), TextStyle::Small)
    };
    let name = line(name);
    let height = name.size().y;
    if 2.0 * height <= area.height() + 2.0 {
        let top = area.center().y - height;
        ui.painter().galley(pos2(area.left(), top), name, color);
        let weak = ui.visuals().weak_text_color();
        let place = pos2(area.left(), top + height);
        ui.painter().galley(place, line(details), weak);
    } else {
        let top = area.center().y - height / 2.0;
        ui.painter().galley(pos2(area.left(), top), name, color);
    }
}

/// Shows that both ends can be dragged.
fn grips(ui: &egui::Ui, place: Rect, color: egui::Color32) {
    if place.width() < 24.0 {
        return;
    }
    let half = place.height() / 5.0;
    for x in [place.left() + 4.5, place.right() - 4.5] {
        let middle = place.center().y;
        let stroke = Stroke::new(2.0, color);
        ui.painter().vline(x, middle - half..=middle + half, stroke);
    }
}
