//! The whole editor, operated like a user does it.

use eframe::egui::{Event, Key, Modifiers, Rect, pos2, vec2};
use sekans_project::{Clip, SoundLayer, Source, TextLayer, TextStyle};

use super::{sources::tests::FakeFiles, *};
use crate::{screen::Screen, sound::timeline::TimelineSound};

pub fn editor() -> Editor {
    let files = Arc::new(FakeFiles {
        path: Some("C:\\Müzik\\şarkı.mp3"),
        frames: Ok(600),
    });
    Editor::new(files, None, blind())
}

/// A preview that never gets ready.
pub fn blind() -> Live {
    Live::with(
        prepare::Preparations::none(),
        Box::new(stage::Placeholder::new()),
        TimelineSound::silent(),
    )
}

/// Two games of 10 and 5 seconds, a text, a song and a voice.
pub fn filled() -> Editor {
    let mut project = Project::new("Deneme");
    let game = Arc::new(ProjectConfig::default());
    for frames in [600, 300] {
        let end = project.clips().len();
        let source = Source::Simulation(Arc::clone(&game));
        project.add_clip(end, source, frames).unwrap();
    }
    let mut text = TextLayer::new("Kaç top olacak?", 60, 240);
    text.center.y = 480.0;
    project.add_text(text).unwrap();
    for (kind, path, frames, start) in [
        (SoundKind::Music, "C:\\Müzik\\şarkı.mp3", 900, 0),
        (SoundKind::Voice, "C:\\Kayıt\\giriş.wav", 200, 400),
    ] {
        let sound = SoundLayer::new(kind, path, frames, start);
        project.add_sound(sound).unwrap();
    }
    let mut editor = editor();
    editor.desk = Desk::new(project);
    editor
}

pub fn draw(editor: &mut Editor, ui: &mut egui::Ui) {
    let game = ProjectConfig::default();
    editor.update(ui);
    egui::Panel::top("toolbar").show(ui, |ui| {
        // The export is tested with the whole window.
        let mut exports = crate::export::tests::scripted().0;
        editor.toolbar(ui, Some(&game), &mut exports);
    });
    egui::Panel::bottom("status").show(ui, |ui| editor.status_line(ui));
    editor.show(ui, Some(&game));
}

fn screen(editor: Editor) -> Screen<Editor> {
    let mut screen = Screen::with_width(1280.0, editor, draw);
    // High enough for all settings at once.
    screen.set_height(1400.0);
    screen
}

const FIRST: &str = "Klip 1: Top Katlama, 0:10,00";
const SECOND: &str = "Klip 2: Top Katlama, 0:05,00";
const TEXT: &str = "Yazı: Kaç top olacak?, 0:04,00";
const MUSIC: &str = "Müzik: şarkı.mp3, 0:15,00";
const VOICE: &str = "Konuşma: giriş.wav, 0:03,20";

fn clips(screen: &Screen<Editor>) -> Vec<(u64, u32, u32)> {
    let clips = screen.state.desk.project().clips().iter();
    clips.map(|clip| (clip.id, clip.start, clip.end)).collect()
}

/// Points per frame.
fn scale(screen: &Screen<Editor>) -> f32 {
    (screen.bounds(FIRST).width() + 1.0) / 600.0
}

fn seek(screen: &mut Screen<Editor>, frame: u64) {
    screen.state.desk.seek(frame);
    screen.frame(vec![]);
}

fn wait(screen: &mut Screen<Editor>) {
    for _ in 0..12_000 {
        if screen.state.search.is_none() {
            screen.frame(vec![]);
            screen.frame(vec![]);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
        screen.frame(vec![]);
    }
    panic!("never ready");
}

#[test]
fn an_empty_project_tells_what_to_do() {
    let mut screen = screen(editor());
    assert!(screen.shows("Videonun ilk klibini ekle"));
    for name in ["Oynat", "Böl", "Geri al", "Yinele", "Video üret"] {
        assert!(screen.is_disabled(name), "{name}");
    }
    // S explains why nothing happens.
    screen.press(Key::S);
    assert!(screen.shows("Burada bölünecek klip yok."));
    // The buttons on the stage work like those above.
    let above = screen.bounds("Oyunu ekle");
    let places = screen.controls();
    let on_stage = places
        .iter()
        .find(|(name, place)| name == "Oyunu ekle" && *place != above);
    screen.click_at(on_stage.unwrap().1.center());
    assert!(screen.shows("Oyun hazırlanıyor..."));
    assert!(screen.is_disabled("Oyunu ekle"));
    wait(&mut screen);
    let clip: &Clip = &screen.state.desk.project().clips()[0];
    assert!(matches!(&clip.source, Source::Simulation(game) if **game == ProjectConfig::default()));
    assert!(clip.source_frames > 180);
    assert!(screen.shows("Oyun klibi"), "it is selected");
    assert!(!screen.shows("Videonun ilk klibini ekle"));
}

#[test]
fn files_are_added_or_refused() {
    let mut screen = screen(filled());
    seek(&mut screen, 120);
    screen.click("Müzik ekle");
    wait(&mut screen);
    let sound = screen.state.desk.project().sounds().last().unwrap().clone();
    assert_eq!((sound.start, sound.source_end), (120, 600));
    assert_eq!(
        screen.state.desk.selected(),
        sekans_project::Item::Sound(sound.id)
    );
    screen.click("Video ekle");
    wait(&mut screen);
    assert_eq!(clips(&screen).len(), 3);

    let fake = |path, frames| Arc::new(FakeFiles { path, frames });
    screen.state.files = fake(Some("a.mp3"), Err("Bu dosya okunamıyor."));
    screen.click("Ses kaydı ekle");
    wait(&mut screen);
    assert!(screen.shows("Bu dosya okunamıyor."));
    // Whoever closes the dialog knows that.
    screen.state.files = fake(None, Ok(1));
    screen.click("Video ekle");
    wait(&mut screen);
    assert!(!screen.shows("Bu dosya okunamıyor."));
    screen.state.files = fake(Some("a.mp4"), Ok(0));
    screen.click("Video ekle");
    screen.click("İptal");
    assert!(screen.state.search.is_none());
    assert_eq!(clips(&screen).len(), 3);
}

#[test]
fn a_click_selects_and_delete_removes() {
    let mut screen = screen(filled());
    assert!(screen.shows("Kısa yollar"));
    for (item, title) in [
        (FIRST, "Oyun klibi"),
        (TEXT, "Metin"),
        (MUSIC, "Yükselme"),
        (VOICE, "Konuşulan metin"),
    ] {
        screen.click(item);
        assert!(screen.shows(title), "{item}");
    }
    screen.press(Key::Delete);
    assert!(!screen.shows(VOICE) && screen.shows("Kısa yollar"));
    screen.click(SECOND);
    screen.click("Klibi sil");
    assert_eq!(clips(&screen), [(1, 0, 600)]);
    // Next to the items nothing is selected.
    screen.click(FIRST);
    let row = screen.bounds(TEXT);
    screen.click_at(row.right_center() + vec2(200.0, 0.0));
    assert!(screen.shows("Kısa yollar"));
}

#[test]
fn edges_trim_and_one_step_goes_back() {
    let mut screen = screen(filled());
    let scale = scale(&screen);
    let place = screen.bounds(SECOND);
    let edge = pos2(place.right() - 3.0, place.center().y);
    screen.drag(edge, edge - vec2(120.0 * scale, 0.0));
    let end = clips(&screen)[1].2;
    assert!(end.abs_diff(180) <= 2, "{end}");
    let place = screen.bounds(FIRST);
    let edge = pos2(place.left() + 3.0, place.center().y);
    let to = edge + vec2(200.0 * scale, 0.0);
    screen.hold(edge, to);
    let start = clips(&screen)[0].1;
    assert!(start.abs_diff(200) <= 2, "{start}");
    // The start follows the mouse; released, the clip moves to its place.
    let name = format!(
        "Klip 1: Top Katlama, {}",
        time::format(u64::from(600 - start))
    );
    let held = screen.bounds(&name);
    assert!((held.left() - place.left() - 200.0 * scale).abs() < 3.0);
    assert!((held.right() - place.right()).abs() < 1.0);
    screen.release(to);
    screen.frame(vec![]);
    assert!((screen.bounds(&name).left() - place.left()).abs() < 1.0);

    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(clips(&screen), [(1, 0, 600), (2, 0, end)]);
    screen.click("Geri al");
    assert_eq!(clips(&screen), [(1, 0, 600), (2, 0, 300)]);
    assert!(screen.is_disabled("Geri al"));
    screen.press_with(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(clips(&screen)[1].2, end);
    screen.press_with(Modifiers::COMMAND, Key::Y);
    assert_eq!(clips(&screen)[0].1, start);
    assert!(screen.is_disabled("Yinele"));
}

#[test]
fn escape_takes_a_drag_back() {
    let mut screen = screen(filled());
    for item in [TEXT, SECOND] {
        let from = screen.bounds(item).center();
        let to = from - vec2(300.0, 0.0);
        screen.hold(from, to);
        screen.press(Key::Escape);
        screen.release(to);
        assert!(!screen.state.desk.can_undo(), "{item}");
        assert_eq!(clips(&screen)[0].0, 1);
    }
}

#[test]
fn texts_move_and_stick_to_the_playhead() {
    let mut screen = screen(filled());
    let scale = scale(&screen);
    seek(&mut screen, 500);
    let from = screen.bounds(TEXT).center();
    // Four frames too far; the start is caught.
    screen.drag(from, from + vec2(444.0 * scale, 0.0));
    let text = screen.state.desk.project().texts()[0].clone();
    assert_eq!((text.start, text.length), (500, 240));
    let place = screen.bounds(TEXT);
    let edge = pos2(place.right() - 3.0, place.center().y);
    screen.drag(edge, edge + vec2(100.0 * scale, 0.0));
    let length = screen.state.desk.project().texts()[0].length;
    assert!(length.abs_diff(340) <= 3, "{length}");
}

#[test]
fn clips_change_places() {
    let mut screen = screen(filled());
    let from = screen.bounds(SECOND).center();
    let to = pos2(screen.bounds(FIRST).left() + 20.0, from.y);
    screen.hold(from, to);
    assert_eq!(clips(&screen)[0].0, 1, "not dropped yet");
    screen.release(to);
    assert_eq!(clips(&screen)[0].0, 2);
    // The same without a mouse.
    screen.click("Sağa taşı");
    assert_eq!(clips(&screen)[0].0, 1);
    assert!(screen.is_disabled("Sağa taşı"));
}

#[test]
fn clips_are_split_at_the_playhead() {
    let mut screen = screen(filled());
    seek(&mut screen, 250);
    screen.press(Key::S);
    assert_eq!(clips(&screen)[..2], [(1, 0, 250), (6, 250, 600)]);
    assert!(screen.shows("Klip 2: Top Katlama, 0:05,50"));
    screen.click("Böl");
    assert!(screen.shows("Klip burada bölünemez: iki tarafta da en az bir kare kalmalı."));
    // The next thing that works takes the message away.
    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(clips(&screen).len(), 2);
    assert!(!screen.shows("Klip burada bölünemez: iki tarafta da en az bir kare kalmalı."));
}

#[test]
fn keys_move_the_playhead() {
    let mut screen = screen(filled());
    let frame = |screen: &Screen<Editor>| screen.state.desk.playback.frame();
    screen.press(Key::End);
    assert_eq!(frame(&screen), 900);
    screen.press(Key::ArrowRight);
    screen.press(Key::ArrowLeft);
    assert_eq!(frame(&screen), 899);
    screen.press(Key::Home);
    screen.press(Key::ArrowRight);
    assert_eq!(frame(&screen), 1);
    assert!(screen.shows("0:00,01 / 0:15,00"));
    // An item that has the keyboard is selected and leaves the arrows alone.
    let clip = screen.bounds(FIRST);
    let mut steps = 0;
    while screen.focused() != Some(clip) {
        screen.press(Key::Tab);
        steps += 1;
        assert!(steps < 100, "never gets there");
    }
    assert!(screen.shows("Oyun klibi"));
    screen.press(Key::ArrowRight);
    assert_eq!((frame(&screen), screen.focused()), (2, Some(clip)));
}

#[test]
fn the_ruler_moves_the_playhead() {
    let mut screen = screen(filled());
    let ruler = screen.bounds("Oynatma imleci");
    let scale = scale(&screen);
    let at = |frame: f32| pos2(ruler.left() + frame * scale, ruler.center().y);
    screen.click_at(at(300.0));
    assert!(screen.state.desk.playback.frame().abs_diff(300) <= 1);
    screen.drag(at(300.0), at(450.0));
    assert!(screen.state.desk.playback.frame().abs_diff(450) <= 1);
}

#[test]
fn it_plays_to_the_end() {
    let mut screen = screen(filled());
    seek(&mut screen, 880);
    screen.state.toggle();
    screen.frame(vec![]);
    assert!(screen.shows("Duraklat"));
    for _ in 0..10 {
        screen.frame(vec![]);
    }
    assert!(screen.shows("Oynat") && screen.shows("0:15,00 / 0:15,00"));
}

#[test]
fn a_text_is_written_and_never_empty() {
    let mut screen = screen(filled());
    screen.click(TEXT);
    let field = |screen: &Screen<Editor>| {
        let fields = screen.all_bounds(egui::accesskit::Role::MultilineTextInput);
        fields[0].center()
    };
    let stored = |screen: &Screen<Editor>| screen.state.desk.project().texts()[0].text.clone();
    screen.click_at(field(&screen));
    screen.press_with(Modifiers::COMMAND, Key::A);
    // Letters are letters here.
    screen.press(Key::Delete);
    assert!(screen.shows("Yazı boş olamaz. Bir şey yazmazsan eskisi geri gelir."));
    assert_eq!(stored(&screen), "Kaç top olacak?");
    for letters in ["S", "on"] {
        screen.frame(vec![Event::Text(letters.to_owned())]);
    }
    screen.press(Key::S);
    assert_eq!(stored(&screen), "Son");
    assert_eq!(clips(&screen).len(), 2);
    // The whole word is one step.
    screen.click(MUSIC);
    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(stored(&screen), "Kaç top olacak?");
    assert!(!screen.state.desk.can_undo());
}

#[test]
fn every_style_of_a_text_can_have_a_box() {
    let mut screen = screen(filled());
    let look = |screen: &Screen<Editor>| {
        let text = &screen.state.desk.project().texts()[0];
        (text.style, text.boxed)
    };
    screen.click(TEXT);
    screen.click("Kutu");
    assert_eq!(look(&screen), (TextStyle::Outlined, true));
    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(look(&screen), (TextStyle::Outlined, false));
    assert!(!screen.state.desk.can_undo());

    screen.click("Biçim: Sade");
    let warning = "Yalnızca hafif gölgeli; açık renkli görüntüde zor okunur.";
    assert!(screen.shows(warning));
    screen.click("Kutu");
    assert_eq!(look(&screen), (TextStyle::Plain, true));
    assert!(!screen.shows(warning));
    // Another style keeps the box.
    screen.click("Biçim: Neon");
    assert_eq!(look(&screen), (TextStyle::Neon, true));
    screen.click("Kutu");
    assert_eq!(look(&screen), (TextStyle::Neon, false));
}

#[test]
fn settings_change_the_clip() {
    let mut screen = screen(filled());
    screen.click(FIRST);
    screen.click("Hız: 0,5x");
    assert_eq!(screen.state.desk.project().clips()[0].length(), 1200);
    screen.click("Sustur");
    assert!(screen.shows("Klip 1: Top Katlama, 0:20,00 · 0,5x · sessiz"));
    // The end can be typed; more than there is becomes the last moment.
    for (typed, end) in [("0:05,30", 330), ("99", 600)] {
        let now = time::format(clips(&screen)[0].2.into());
        screen.click(&now);
        screen.press_with(Modifiers::COMMAND, Key::A);
        screen.frame(vec![Event::Text(typed.to_owned())]);
        screen.press(Key::Enter);
        assert_eq!(clips(&screen)[0].2, end, "{typed}");
    }
    screen.click("Final tekrarı ekle");
    let replay = &screen.state.desk.project().clips()[1];
    assert_eq!((replay.start, replay.end, replay.speed), (420, 600, 50));
    assert_eq!(screen.state.desk.playback.frame(), 1200);
}

/// A slider that is dragged is one step back.
#[test]
fn music_comes_with_a_word_about_copyright() {
    let mut screen = screen(filled());
    screen.click(MUSIC);
    assert!(screen.shows(inspector::COPYRIGHT));
    screen.click(VOICE);
    assert!(!screen.shows(inspector::COPYRIGHT));
}

#[test]
fn a_slider_is_one_step() {
    let mut screen = screen(filled());
    screen.click(MUSIC);
    let slider = screen.all_bounds(egui::accesskit::Role::Slider);
    let slider = slider[0];
    screen.drag(slider.center(), slider.center() - vec2(60.0, 0.0));
    let volume = screen.state.desk.project().sounds()[0].volume;
    assert!(volume < 0.9, "{volume}");
    screen.press_with(Modifiers::COMMAND, Key::Z);
    assert_eq!(screen.state.desk.project().sounds()[0].volume, 1.0);
    assert!(!screen.state.desk.can_undo());
}

/// Ten minutes with 200 items.
pub fn long() -> Editor {
    let mut project = Project::new("Uzun");
    let game = Arc::new(ProjectConfig::default());
    for index in 0..50 {
        let source = Source::Simulation(Arc::clone(&game));
        project.add_clip(index, source, 720).unwrap();
        for offset in 0..2 {
            let start = index as u64 * 720 + offset * 200;
            let text = TextLayer::new(format!("Yazı {index}"), start, 300);
            project.add_text(text).unwrap();
        }
        let path = format!("ses {index}.wav");
        let sound = SoundLayer::new(SoundKind::Voice, path, 400, index as u64 * 720);
        project.add_sound(sound).unwrap();
    }
    let mut editor = editor();
    editor.desk = Desk::new(project);
    editor
}

#[test]
fn a_long_project_is_drawn_quickly() {
    let mut screen = screen(long());
    let clip = screen.bounds("Klip 20: Top Katlama, 0:12,00");
    let began = std::time::Instant::now();
    screen.hold(clip.center(), clip.center() + vec2(100.0, 0.0));
    for _ in 0..26 {
        screen.frame(vec![]);
    }
    let each = began.elapsed() / 30;
    println!("{each:?} per frame");
    // Without optimization, on any computer. It is far less in the finished program.
    assert!(each < Duration::from_millis(100), "{each:?}");
}

#[test]
fn zooming_with_the_mouse_keeps_its_place() {
    let mut screen = screen(long());
    let before = screen.bounds("Klip 20: Top Katlama, 0:12,00");
    let pointer = before.center();
    for _ in 0..4 {
        screen.frame(vec![Event::PointerMoved(pointer), Event::Zoom(1.5)]);
    }
    screen.frame(vec![]);
    let after: Rect = screen.bounds("Klip 20: Top Katlama, 0:12,00");
    assert!(after.width() > 4.0 * before.width(), "{after:?}");
    assert!((after.center().x - pointer.x).abs() < 3.0, "{after:?}");
    // What is not visible is not drawn.
    assert!(!screen.shows("Klip 50: Top Katlama, 0:12,00"));
    screen.click("Sığdır");
    screen.frame(vec![]);
    assert_eq!(screen.bounds("Klip 20: Top Katlama, 0:12,00"), before);
}
