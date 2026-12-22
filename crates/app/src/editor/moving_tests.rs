//! Texts are moved on the picture like a user does it.

use std::{cell::RefCell, rc::Rc};

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2, pos2, vec2};
use sekans_project::{Item, Point, TextLayer};
use sekans_render::{Compositor, Gpu};

use super::{
    prepare::Preparations,
    sources::tests::FakeFiles,
    stage::{LiveStage, Stage, TextPlace, View},
    tests::{draw, filled},
    *,
};
use crate::{
    app::{MIN_WINDOW_SIZE, WINDOW_SIZE},
    screen::Screen,
    sound::timeline::TimelineSound,
};

/// On the stage; the timeline also tells how long it is.
const TEXT: &str = "Yazı: Kaç top olacak?";
/// The pretended text is so many pixels wide.
const WIDTH: f32 = 540.0;

/// The text is visible, but the picture never gets ready.
fn screen_of(size: Vec2, editor: Editor) -> Screen<Editor> {
    let mut screen = Screen::with_width(size.x, editor, draw);
    screen.set_height(size.y);
    screen.state.seek(100);
    screen.frame(vec![]);
    screen
}

fn screen() -> Screen<Editor> {
    screen_of(WINDOW_SIZE, filled())
}

fn center(screen: &Screen<Editor>) -> (f32, f32) {
    let Point { x, y } = screen.state.desk.project().texts()[0].center;
    (x, y)
}

fn put(screen: &mut Screen<Editor>, x: f32, y: f32) {
    let mut text = screen.state.desk.project().texts()[0].clone();
    text.center = Point { x, y };
    screen.state.desk = {
        let mut project = screen.state.desk.project().clone();
        project.replace_text(text).unwrap();
        Desk::new(project)
    };
    screen.state.seek(100);
    screen.frame(vec![]);
}

/// Points per pixel of the video, in a window where the text is not tiny.
fn scale(screen: &Screen<Editor>) -> f32 {
    (screen.bounds(TEXT).width() - 6.0) / WIDTH
}

/// Lines from the top to the bottom of the picture, and from one side to the other.
fn guides(screen: &Screen<Editor>) -> (usize, usize) {
    let timeline = screen.bounds("Oynat").top();
    let lines = screen
        .shapes()
        .iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::LineSegment { points: [a, b], .. } if b.y < timeline => Some(b - a),
            _ => None,
        });
    let (down, across): (Vec<_>, Vec<_>) = lines.partition(|way| way.x == 0.0);
    // One on each side of the text, with dark edges below it.
    (down.len() / 4, across.len() / 4)
}

#[test]
fn a_click_selects_and_moves_nothing() {
    let mut screen = screen();
    let place = screen.bounds(TEXT);
    screen.click(TEXT);
    let id = screen.state.desk.project().texts()[0].id;
    assert_eq!(screen.state.desk.selected(), Item::Text(id));
    screen.frame(vec![]);
    assert!(screen.shows("Metin"), "its settings are open");
    // Not even when the hand is slow and trembles.
    let pos = place.center();
    screen.hold(pos, pos + vec2(2.0, 0.0));
    for _ in 0..5 {
        screen.frame(vec![]);
    }
    screen.release(pos + vec2(2.0, 0.0));
    assert!(!screen.state.desk.can_undo());
    // Next to it, a click takes the selection away, but only that of a text.
    let beside = place.center_bottom() + vec2(0.0, 40.0);
    screen.click_at(beside);
    assert_eq!(screen.state.desk.selected(), Item::Project);
    let clip = screen.state.desk.project().clips()[0].id;
    screen.state.desk.select(Item::Clip(clip));
    screen.click_at(beside);
    assert_eq!(screen.state.desk.selected(), Item::Clip(clip));
}

#[test]
fn a_text_follows_the_mouse_in_one_step() {
    let mut screen = screen();
    let scale = scale(&screen);
    let place = screen.bounds(TEXT);
    let from = place.left_center() + vec2(12.0, 2.0);
    let way = vec2(-20.0, 90.0);
    screen.hold(from, from + way);
    let moved = screen.bounds(TEXT);
    assert!((moved.center() - place.center() - way).length() < 0.5);
    let (x, y) = center(&screen);
    assert!((x - 540.0 - way.x / scale).abs() <= 0.5, "{x}");
    assert!((y - 480.0 - way.y / scale).abs() <= 0.5, "{y}");
    assert_eq!((x.fract(), y.fract()), (0.0, 0.0));
    screen.release(from + way);
    assert_eq!(center(&screen), (x, y));
    // The next drag is a step of its own.
    let from = screen.bounds(TEXT).center();
    screen.drag(from, from + vec2(0.0, 30.0));
    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(center(&screen), (x, y));
    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(center(&screen), (540.0, 480.0));
    assert!(!screen.state.desk.can_undo());
}

#[test]
fn a_text_at_the_edge_moves_at_once() {
    let mut screen = screen();
    let scale = scale(&screen);
    for (x, y, way) in [(0.0, 0.0, 25.0), (1080.0, 1920.0, -25.0)] {
        put(&mut screen, x, y);
        let place = screen.bounds(TEXT);
        let from = place.center();
        screen.hold(from, from + vec2(way, way));
        let moved = screen.bounds(TEXT).center() - from;
        assert!((moved - vec2(way, way)).length() < 0.5, "{moved:?}");
        // Far outside it stays at the edge, and comes back with the mouse.
        let outside = from - vec2(way, way) * 40.0;
        screen.frame(vec![Event::PointerMoved(outside), Event::PointerGone]);
        screen.frame(vec![]);
        assert!((screen.bounds(TEXT).center() - from).length() < 0.5);
        let (x, y) = center(&screen);
        assert!((0.0..=1080.0).contains(&x) && (0.0..=1920.0).contains(&y));
        assert!((x - 540.0).abs() > 100.0, "as it is seen: {x}");
        screen.release(outside);
        assert!(!screen.state.mover.is_dragging());
    }
    assert!(scale > 0.1);
}

#[test]
fn the_middle_catches_and_shows_a_line() {
    let mut screen = screen();
    let scale = scale(&screen);
    let from = screen.bounds(TEXT).center();
    assert_eq!(guides(&screen), (0, 0));
    for (way, caught, lines) in [
        (vec2(3.0, 60.0), (true, false), (1, 0)),
        (vec2(40.0, 480.0 * scale - 3.0), (false, true), (0, 1)),
        (vec2(-4.0, 480.0 * scale + 4.0), (true, true), (1, 1)),
        (vec2(9.0, 60.0), (false, false), (0, 0)),
    ] {
        screen.hold(from, from + way);
        let (x, y) = center(&screen);
        assert_eq!((x == 540.0, y == 960.0), caught, "{way:?}");
        assert_eq!(guides(&screen), lines, "{way:?}");
        screen.release(from + way);
        assert_eq!(guides(&screen), (0, 0));
        screen.press_with(Modifiers::COMMAND, Key::Z);
    }
}

#[test]
fn the_front_text_is_held_unless_the_other_one_is_selected() {
    let mut screen = screen();
    let mut project = screen.state.desk.project().clone();
    let back = project.texts()[0].id;
    let mut text = TextLayer::new("Kaç top", 60, 240);
    text.center.y = 480.0;
    let front = project.add_text(text).unwrap();
    screen.state.desk = Desk::new(project);
    screen.state.seek(100);
    screen.frame(vec![]);
    let place = screen.bounds(TEXT).center();
    let selected = |screen: &Screen<Editor>| screen.state.desk.selected();
    screen.click_at(place);
    assert_eq!(selected(&screen), Item::Text(front));
    screen.state.desk.select(Item::Text(back));
    screen.frame(vec![]);
    screen.drag(place, place + vec2(0.0, 50.0));
    assert_eq!(selected(&screen), Item::Text(back));
    let texts = screen.state.desk.project().texts();
    assert!(texts[0].center.y > 500.0 && texts[1].center.y == 480.0);
}

#[test]
fn escape_puts_it_back_and_other_keys_wait() {
    let mut screen = screen();
    let from = screen.bounds(TEXT).center();
    let to = from + vec2(30.0, 60.0);
    screen.hold(from, to);
    let moved = center(&screen);
    for key in [Key::Delete, Key::S] {
        screen.press(key);
    }
    screen.press_with(Modifiers::COMMAND, Key::Z);
    screen.state.toggle();
    assert!(!screen.state.desk.playback.is_playing());
    assert_eq!(center(&screen), moved);
    assert_eq!(screen.state.desk.project().clips().len(), 2);
    screen.press(Key::Escape);
    assert_eq!(center(&screen), (540.0, 480.0));
    // The button is still down.
    screen.frame(vec![Event::PointerMoved(to + vec2(20.0, 20.0))]);
    screen.release(to);
    assert_eq!(center(&screen), (540.0, 480.0));
    assert!(!screen.state.desk.can_undo());
    // Whoever brings it back by hand has changed nothing either.
    screen.hold(from, to);
    screen.frame(vec![Event::PointerMoved(from)]);
    screen.release(from);
    assert!(!screen.state.desk.can_undo());
}

#[test]
fn a_window_that_loses_the_mouse_lets_go() {
    let mut screen = screen();
    let from = screen.bounds(TEXT).center();
    screen.hold(from, from + vec2(0.0, 50.0));
    let moved = center(&screen);
    screen.frame(vec![Event::WindowFocused(false)]);
    screen.frame(vec![Event::PointerMoved(from)]);
    assert!(!screen.state.mover.is_dragging());
    assert_eq!(center(&screen), moved);
}

#[test]
fn holding_a_text_pauses() {
    let mut screen = screen();
    screen.state.toggle();
    screen.frame(vec![]);
    assert!(screen.state.desk.playback.is_playing());
    let pos = screen.bounds(TEXT).center();
    screen.frame(vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]);
    assert!(!screen.state.desk.playback.is_playing());
}

#[test]
fn a_tiny_text_can_be_held_in_the_smallest_window() {
    let mut screen = screen_of(MIN_WINDOW_SIZE, filled());
    for y in [480.0, 0.0, 1920.0] {
        put(&mut screen, 540.0, y);
        let place = screen.bounds(TEXT);
        assert!(place.width() >= 24.0 && place.height() >= 24.0, "{place:?}");
        let from = place.center() + vec2(0.0, 10.0);
        let way = if y > 1000.0 { -20.0 } else { 20.0 };
        let before = center(&screen).1;
        screen.drag(from, from + vec2(0.0, way));
        let moved = center(&screen).1 - before;
        assert!(moved * way > 0.0 && moved.abs() > 100.0, "{y}: {moved}");
    }
}

#[test]
fn nothing_moves_while_a_project_is_opened() {
    let from = screen().bounds(TEXT).center();
    let mut screen = Screen::with_width(WINDOW_SIZE.x, filled(), |editor, ui| {
        // Like the editor itself while it waits.
        ui.disable();
        draw(editor, ui);
    });
    screen.set_height(WINDOW_SIZE.y);
    screen.state.seek(100);
    screen.frame(vec![]);
    screen.drag(from, from + vec2(0.0, 50.0));
    screen.click_at(from);
    assert_eq!(center(&screen), (540.0, 480.0));
    assert_eq!(screen.state.desk.selected(), Item::Project);
}

#[test]
fn a_selected_text_at_rest_draws_nothing_new() {
    let mut screen = screen();
    let from = screen.bounds(TEXT).center();
    screen.hold(from, from + vec2(0.0, 50.0));
    // Everything fades in within a second.
    for _ in 0..4 {
        screen.frame(vec![]);
    }
    assert_eq!(screen.repaint_after, Duration::MAX, "in the hand");
    screen.release(from + vec2(0.0, 50.0));
    for _ in 0..4 {
        screen.frame(vec![]);
    }
    assert_eq!(screen.repaint_after, Duration::MAX, "selected");
}

/// The stage of the window, with a second pair of eyes.
struct Shared(Rc<RefCell<LiveStage>>);

impl Stage for Shared {
    fn paint(&mut self, ui: &mut egui::Ui, view: View, area: egui::Rect) {
        self.0.borrow_mut().paint(ui, view, area);
    }

    fn text_places(&mut self, project: &Project, frame: u64) -> Vec<TextPlace> {
        self.0.borrow_mut().text_places(project, frame)
    }
}

/// Middle of everything white.
fn white_middle(pixels: &[u8]) -> Pos2 {
    let mut area = egui::Rect::NOTHING;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[..3].iter().all(|part| *part > 240) {
            area.extend_with(pos2((index % 1080) as f32, (index / 1080) as f32));
        }
    }
    area.center()
}

#[test]
fn the_real_picture_shows_the_text_where_it_was_dropped() {
    const NAME: &str = "Yazı: HHHH";
    let gpu = match Gpu::headless() {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("skipped: {error}");
            return;
        }
    };
    let compositor = || Compositor::new(gpu.device.clone(), gpu.queue.clone()).unwrap();
    let stage = LiveStage::with(compositor(), egui::TextureId::User(0), || {});
    let stage = Rc::new(RefCell::new(stage));
    let live = Live::with(
        Preparations::none(),
        Box::new(Shared(Rc::clone(&stage))),
        TimelineSound::silent(),
    );
    let files = Arc::new(FakeFiles {
        path: None,
        frames: Ok(1),
    });
    let mut project = filled().desk.project().clone();
    let id = project.texts()[0].id;
    project.remove_text(id).unwrap();
    let mut text = TextLayer::new("HHHH", 60, 240);
    // Beyond the edge, so it is drawn further inside.
    text.center = Point { x: 0.0, y: 480.0 };
    project.add_text(text).unwrap();
    let mut editor = Editor::new(files, None, live);
    editor.desk = Desk::new(project);
    let mut screen = screen_of(WINDOW_SIZE, editor);
    let middle = || white_middle(&stage.borrow().pixels());

    let start = middle();
    assert!(start.x > 48.0 && (start.y - 480.0).abs() < 3.0, "{start:?}");
    let from = screen.bounds(NAME).center();
    for way in [vec2(30.0, 50.0), vec2(60.0, 120.0)] {
        screen.hold(from, from + way);
        let (x, y) = center(&screen);
        let seen = middle();
        assert!((seen - pos2(x, y)).length() < 4.0, "{seen:?}, {x} {y}");
        assert!(seen.x > start.x + 50.0 && seen.y > start.y + 50.0);
        screen.press(Key::Escape);
        screen.release(from + way);
        assert_eq!(middle(), start);
    }

    // The guide is on the screen, but the picture is the one of the video.
    let text = screen.state.desk.project().texts()[0].clone();
    put(&mut screen, 600.0, text.center.y);
    let from = screen.bounds(NAME).center();
    screen.hold(from, from + vec2(0.0, 60.0));
    let scale = (screen.bounds(NAME).center().y - from.y) / (center(&screen).1 - 480.0);
    let to = from + vec2(-60.0 * scale + 2.0, 60.0);
    screen.frame(vec![Event::PointerMoved(to)]);
    screen.frame(vec![]);
    assert_eq!(center(&screen).0, 540.0);
    let mut plain = compositor();
    let texts = sekans_export::project::texts_at(screen.state.desk.project(), 100);
    plain.render(None, &texts).unwrap();
    assert!(stage.borrow().pixels() == plain.read_rgba().unwrap());
}
