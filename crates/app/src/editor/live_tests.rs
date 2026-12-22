//! The preview inside the editor, with pretended copies, and with real ones made by FFmpeg.

use std::{
    cell::RefCell,
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::OnceLock,
    time::Instant,
};

use eframe::egui::accesskit::Role;
use sekans_export::CancelToken;
use sekans_project::Source;
use sekans_render::{Compositor, Gpu, wgpu};

use super::{
    prepare::{Copy, Maker, Order, Part, Preparations, Product, tests::FakeMaker},
    sources::tests::FakeFiles,
    stage::{LiveStage, Stage, TextPlace, View},
    tests::draw,
    *,
};
use crate::{screen::Screen, settings::store::tests::TestFolder, sound::timeline::TimelineSound};

fn video(path: &str) -> Source {
    Source::Video {
        path: path.to_owned(),
    }
}

fn editor(project: Project, maker: Arc<dyn Maker>) -> Editor {
    let files = Arc::new(FakeFiles {
        path: Some("yeni.mp4"),
        frames: Ok(600),
    });
    let live = Live::with(
        Preparations::new(maker, || {}),
        Box::new(stage::Placeholder::new()),
        TimelineSound::silent(),
    );
    let mut editor = Editor::new(files, None, live);
    editor.desk = Desk::new(project);
    editor
}

/// Clips of 100 frames each.
fn project(paths: &[&str]) -> Project {
    let mut project = Project::new("");
    for path in paths {
        let end = project.clips().len();
        project.add_clip(end, video(path), 100).unwrap();
    }
    project
}

fn screen(editor: Editor) -> Screen<Editor> {
    let mut screen = Screen::with_width(1280.0, editor, draw);
    screen.set_height(1000.0);
    screen
}

fn wait_for(screen: &mut Screen<Editor>, text: &str) {
    for _ in 0..10_000 {
        if screen.shows(text) {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
        screen.frame(vec![]);
    }
    panic!("never shows {text}");
}

#[test]
fn every_moment_shows_its_frame_of_its_clip() {
    let mut project = project(&["a.mp4", "b.mp4", "a.mp4"]);
    let ids: Vec<_> = project.clips().iter().map(|clip| clip.id).collect();
    // Shows 40..100, at half speed.
    project.trim_clip(ids[1], 40, 100).unwrap();
    project.set_clip_speed(ids[1], 50).unwrap();
    let maker = Arc::new(FakeMaker::default());
    maker.release("a.mp4");
    let mut screen = screen(editor(project, maker.clone()));
    for (frame, shown) in [
        (0, "a.mp4\n0"),
        (99, "a.mp4\n99"),
        (100, "b.mp4\nÖnizleme hazırlanıyor: %25"),
        (220, "a.mp4\n0"),
        (225, "a.mp4\n5"),
        // Behind the end the last frame stays.
        (320, "a.mp4\n99"),
    ] {
        screen.state.desk.seek(frame);
        wait_for(&mut screen, shown);
    }
    maker.release("b.mp4");
    for (frame, shown) in [(100, "b.mp4\n40"), (103, "b.mp4\n41"), (219, "b.mp4\n99")] {
        screen.state.desk.seek(frame);
        wait_for(&mut screen, shown);
    }
}

#[test]
fn the_row_tells_what_is_prepared_and_what_went_wrong() {
    let maker = Arc::new(FakeMaker::default());
    let mut screen = screen(editor(project(&["a.mp4"]), maker.clone()));
    assert!(screen.shows("Önizleme hazırlanıyor"));
    assert_eq!(screen.all_bounds(Role::ProgressIndicator).len(), 1);
    maker.release("!a.mp4");
    wait_for(&mut screen, "a.mp4\na.mp4 olmadı");
    assert!(screen.shows("Önizleme hazırlanamadı") && !screen.shows("Önizleme hazırlanıyor"));
    screen.click("Yeniden dene");
    wait_for(&mut screen, "Önizleme hazırlanamadı");
    maker.log();
    for _ in 0..5 {
        screen.frame(vec![]);
    }
    assert!(maker.log().is_empty(), "not again by itself");
}

#[test]
fn the_button_plays_and_pauses() {
    let mut screen = screen(editor(project(&["a.mp4"]), Arc::new(FakeMaker::default())));
    for is_playing in [true, false, true] {
        let name = if is_playing { "Oynat" } else { "Duraklat" };
        screen.click(name);
        assert_eq!(screen.state.desk.playback.is_playing(), is_playing);
    }
}

#[test]
fn choosing_a_file_and_leaving_pause_the_playback() {
    let mut screen = screen(editor(project(&["a.mp4"]), Arc::new(FakeMaker::default())));
    let is_playing = |screen: &Screen<Editor>| screen.state.desk.playback.is_playing();
    screen.state.toggle();
    assert!(is_playing(&screen));
    screen.click("Müzik ekle");
    assert!(!is_playing(&screen));
    screen.state.toggle();
    screen.state.leave();
    assert!(!is_playing(&screen));
}

#[test]
fn another_project_with_the_same_revision_is_noticed() {
    let maker = Arc::new(FakeMaker::default());
    for name in ["a.mp4", "b.mp4"] {
        maker.release(name);
    }
    let mut screen = screen(editor(project(&["a.mp4"]), maker));
    wait_for(&mut screen, "a.mp4\n0");
    screen.state.open(project(&["b.mp4"]));
    wait_for(&mut screen, "b.mp4\n0");
}

/// Keeps one FFmpeg and one ffprobe waiting for input until this process ends. While one is
/// running, Windows starts another in 0.1 s instead of 0.8 s.
fn keep_ready() {
    static WAITING: OnceLock<Vec<Child>> = OnceLock::new();
    WAITING.get_or_init(|| {
        let start = |program: &str, output: &[&str]| {
            Command::new(program)
                .args(["-v", "quiet", "-f", "s16le", "-i", "pipe:0"])
                .args(output)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        };
        vec![start("ffmpeg", &["-f", "null", "-"]), start("ffprobe", &[])]
    });
}

/// Runs FFmpeg to make a file for the tests.
pub fn ffmpeg(folder: &TestFolder, name: &str, args: &str) -> String {
    keep_ready();
    let path = folder.0.join(name).to_str().unwrap().to_owned();
    let done = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args.split_whitespace())
        .arg(&path)
        .status();
    assert!(done.unwrap().success());
    path
}

/// The small copy of a second of sound.
pub fn copy_of_a_beep(folder: &TestFolder) -> Arc<SmallCopy> {
    let sound = ffmpeg(folder, "ses.wav", BEEP);
    let workshop = Workshop::new(folder.0.join("onbellek"));
    let order = Order::Copy(video(&sound));
    match workshop.make(&order, &CancelToken::new(), &mut |_, _| {}) {
        Ok(Product::Copy(copy)) => copy,
        other => panic!("{other:?}"),
    }
}

pub const BEEP: &str = "-f lavfi -i sine=440:r=48000:d=1";

#[test]
fn files_are_measured_or_refused_with_a_reason() {
    let folder = TestFolder::new();
    let silent = "-f lavfi -i testsrc=s=160x90:r=30:d=1 -c:v libx264 -preset ultrafast";
    let picture = ffmpeg(&folder, "görüntü.mp4", silent);
    let sound = ffmpeg(&folder, "ses.wav", BEEP);
    let text = folder.0.join("yazı.mp4");
    std::fs::write(&text, "bu bir video değil").unwrap();
    let workshop = Workshop::new(folder.0.join("onbellek"));
    let length = |kind, path: &str| workshop.length(kind, path.as_ref(), &CancelToken::new());
    let music = FileKind::Sound(SoundKind::Music);
    assert_eq!(length(FileKind::Video, &picture), Ok(60));
    assert_eq!(length(music, &sound), Ok(60));
    for (kind, path, reason) in [
        (FileKind::Video, sound.as_str(), "görüntü yok"),
        (music, picture.as_str(), "ses yok"),
        (music, text.to_str().unwrap(), "okunamıyor"),
        (FileKind::Video, "C:\\yok\\yok.mp4", "bulunamadı"),
    ] {
        let problem = length(kind, path).unwrap_err();
        assert!(problem.contains(reason), "{problem}");
    }
    let cancel = CancelToken::new();
    cancel.cancel();
    let fresh = Workshop::new(folder.0.join("onbellek"));
    assert!(fresh.length(music, sound.as_ref(), &cancel).is_err());
}

#[test]
fn real_copies_and_sounds_are_made() {
    let folder = TestFolder::new();
    let cache = folder.0.join("onbellek");
    let sound = ffmpeg(&folder, "ses.wav", BEEP);
    let workshop = Workshop::new(cache.clone());
    let make = |order| workshop.make(&order, &CancelToken::new(), &mut |_, _| {});
    let Ok(Product::Copy(copy)) = make(Order::Copy(video(&sound))) else {
        panic!();
    };
    assert!(copy.has_sound && !copy.has_pictures && copy.path.starts_with(&cache));
    let Ok(Product::Tape(tape)) = make(Order::Sound(Part {
        source: video(&sound),
        from: 30,
        frames: 60,
        speed: 50,
    })) else {
        panic!();
    };
    let mut heard = [[0.0; 2]; 4_800];
    tape.read(20_000, &mut heard);
    let turns = heard
        .windows(2)
        .filter(|pair| pair[0][0] < 0.0 && pair[1][0] >= 0.0);
    // 440 Hz for a tenth of a second.
    assert!(turns.count().abs_diff(44) <= 1);
    drop(tape);
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    // Closing in the middle of the work leaves nothing.
    let game = ProjectConfig::default();
    let mut preparations = Preparations::new(Arc::new(Workshop::new(cache.clone())), || {});
    let mut project = Project::new("");
    let source = Source::Simulation(Arc::new(game));
    project.add_clip(0, source.clone(), 600).unwrap();
    let is_working = |preparations: &Preparations| {
        matches!(preparations.copy(&source), Copy::Working(_))
            && std::fs::read_dir(&cache).unwrap().count() == 2
    };
    let began = Instant::now();
    while !is_working(&preparations) {
        assert!(began.elapsed() < Duration::from_secs(60));
        preparations.update(&project, 1, 0, &Default::default(), 0.0);
        std::thread::sleep(Duration::from_millis(1));
    }
    preparations.finish();
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
}

/// A video, a game, a wide video that is enlarged, and a damaged file; with the picture of the
/// stage. Everything is kept in `folder`.
pub fn shown(gpu: &Gpu, folder: &TestFolder) -> (Editor, wgpu::TextureView) {
    let encode = "-c:v libx264 -preset ultrafast -pix_fmt yuv420p";
    let test = |size: &str| format!("-f lavfi -i testsrc2=s={size}:r=30:d=8 {encode}");
    let film = ffmpeg(folder, "tatil.mp4", &test("1080x1920"));
    let wide = ffmpeg(folder, "manzara.mp4", &test("1920x1080"));
    let broken = folder.0.join("bozuk.mp4").to_str().unwrap().to_owned();
    std::fs::write(&broken, "bu bir video değil").unwrap();
    let mut project = Project::new("Önizleme");
    let game = Source::Simulation(Arc::new(ProjectConfig::default()));
    for source in [video(&film), game, video(&wide), video(&broken)] {
        let end = project.clips().len();
        let id = project.add_clip(end, source, 400).unwrap();
        if end == 2 {
            let crop = sekans_project::Crop {
                center: sekans_project::Point { x: 0.3, y: 0.5 },
                zoom: 2.0,
            };
            project.set_clip_crop(id, crop).unwrap();
        }
    }
    let mut title = sekans_project::TextLayer::new("Kaç top olacak?", 0, 1600);
    title.center.y = 960.0;
    project.add_text(title).unwrap();

    let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone()).unwrap();
    let view = compositor.display_view().clone();
    let stage = LiveStage::with(compositor, egui::TextureId::User(0), || {});
    let workshop = Arc::new(Workshop::new(folder.0.join("onbellek")));
    let live = Live::with(
        Preparations::new(workshop, || {}),
        Box::new(stage),
        TimelineSound::silent(),
    );
    let files = Arc::new(FakeFiles {
        path: None,
        frames: Ok(1),
    });
    let mut editor = Editor::new(files, None, live);
    editor.desk = Desk::new(project);
    (editor, view)
}

/// Measures the picture of the stage.
#[derive(Default)]
struct Watch {
    paints: Vec<f64>,
    late: usize,
    is_right: bool,
}

struct Timed(LiveStage, Rc<RefCell<Watch>>);

impl Stage for Timed {
    fn paint(&mut self, ui: &mut egui::Ui, view: View, area: egui::Rect) {
        let at = view.project.clip_at(view.frame).unwrap();
        let wanted = match view.preparations.copy(&at.clip.source) {
            Copy::Ready(copy) => Some((copy.path.clone(), at.source_frame)),
            _ => None,
        };
        let began = Instant::now();
        self.0.paint(ui, view, area);
        let mut watch = self.1.borrow_mut();
        watch.paints.push(began.elapsed().as_secs_f64() * 1e3);
        let shown = self.0.shown();
        watch.is_right =
            shown.is_some() && shown == wanted.as_ref().map(|(path, frame)| (&**path, *frame));
        watch.late += usize::from(!watch.is_right);
    }

    fn text_places(&mut self, project: &Project, frame: u64) -> Vec<TextPlace> {
        self.0.text_places(project, frame)
    }
}

fn spread(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
    println!(
        "{name}: n={} orta={:.2} ms, %99={:.2} ms, en çok={:.2} ms",
        times.len(),
        at(0.5),
        at(0.99),
        at(1.0)
    );
}

/// Plays and jumps in real time without a window and prints how long everything takes.
#[test]
#[ignore = "ölçüm, --release ile elle çalıştırılır"]
fn measure_the_preview() {
    let folder = TestFolder::new();
    let film = ffmpeg(
        &folder,
        "film.mp4",
        "-f lavfi -i testsrc2=s=1080x1920:r=60:d=12 -f lavfi -i sine=440:r=48000:d=12 -vf \
         noise=alls=12:allf=t -c:v libx264 -preset ultrafast -crf 20 -pix_fmt yuv420p -c:a aac",
    );
    let wide = ffmpeg(
        &folder,
        "genis.mp4",
        "-f lavfi -i testsrc2=s=1920x1080:r=60:d=12 -vf noise=alls=12:allf=t -c:v libx264 \
         -preset ultrafast -crf 20 -pix_fmt yuv420p",
    );
    let gpu = Gpu::headless().unwrap();
    println!("{}", gpu.description());
    let game = Source::Simulation(Arc::new(ProjectConfig::default()));
    for (name, source) in [
        ("oyun", game),
        ("dış video 1080x1920", video(&film)),
        ("dış video 1920x1080", video(&wide)),
    ] {
        println!("--- {name}");
        let began = Instant::now();
        let compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone()).unwrap();
        println!("sahnenin kurulması: {:.1?}", began.elapsed());
        let watch = Rc::new(RefCell::new(Watch::default()));
        let stage = LiveStage::with(compositor, egui::TextureId::User(0), || {});
        let mut project = Project::new("");
        project.add_clip(0, source, 720).unwrap();
        for (start, text) in [(60, "Kaç top olacak?"), (200, "Sonuna kadar izle!")] {
            let mut text = sekans_project::TextLayer::new(text, start, 300);
            text.center.y = 300.0 + start as f32;
            project.add_text(text).unwrap();
        }
        project.split_clip(300).unwrap();
        let workshop = Arc::new(Workshop::new(folder.0.join("onbellek")));
        let live = Live::with(
            Preparations::new(workshop, || {}),
            Box::new(Timed(stage, Rc::clone(&watch))),
            TimelineSound::silent(),
        );
        let files = Arc::new(FakeFiles {
            path: None,
            frames: Ok(1),
        });
        let mut editor = Editor::new(files, None, live);
        editor.desk = Desk::new(project);

        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let clock = Instant::now();
        let mut updates = Vec::new();
        let frame = |editor: &mut Editor, updates: &mut Vec<f64>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    crate::app::WINDOW_SIZE,
                )),
                time: Some(clock.elapsed().as_secs_f64()),
                ..Default::default()
            };
            let began = Instant::now();
            let output = ctx.run_ui(input, |ui| {
                let began = Instant::now();
                editor.update(ui);
                updates.push(began.elapsed().as_secs_f64() * 1e3);
                editor.show(ui, None);
            });
            let time = began.elapsed().as_secs_f64() * 1e3;
            output.drop_without_applying_deltas();
            gpu.device.poll(wgpu::PollType::Poll).unwrap();
            time
        };
        let mut busy = Vec::new();
        while !watch.borrow().is_right {
            busy.push(frame(&mut editor, &mut updates));
            std::thread::sleep(Duration::from_millis(15));
        }
        println!("vekil hazır: {:.1?}", clock.elapsed());
        spread("hazırlanırken bütün arayüz karesi", busy);
        updates.clear();
        *watch.borrow_mut() = Watch::default();
        let mut whole = Vec::new();
        editor.toggle();
        let began = Instant::now();
        for n in 0..600 {
            let due = Duration::from_secs_f64(f64::from(n) / 60.0);
            while began.elapsed() < due {
                std::thread::yield_now();
            }
            whole.push(frame(&mut editor, &mut updates));
        }
        assert!(editor.desk.playback.frame() >= 595);
        let paints = std::mem::take(&mut watch.borrow_mut().paints);
        let slowest: Vec<_> = (0..paints.len())
            .filter(|n| paints[*n] > 4.0)
            .map(|n| format!("{n}: {:.1}", paints[n]))
            .collect();
        println!("4 ms'yi aşan paint, kare: ms = {}", slowest.join(", "));
        let both = paints.iter().zip(&updates).map(|(a, b)| a + b).collect();
        spread("oynarken update", updates.clone());
        spread("oynarken paint", paints);
        spread("oynarken update + paint", both);
        let slow = whole.iter().filter(|time| **time > 1e3 / 60.0).count();
        spread("oynarken bütün arayüz karesi", whole);
        println!(
            "karesi yetişmeyen: {} / 600, 16,7 ms'yi aşan arayüz karesi: {slow}",
            watch.borrow().late
        );
        editor.pause();
        let mut waits = Vec::new();
        for n in 0..200_u64 {
            editor.desk.seek(n * 7919 % 720);
            let began = Instant::now();
            loop {
                frame(&mut editor, &mut updates);
                if watch.borrow().is_right {
                    break;
                }
            }
            waits.push(began.elapsed().as_secs_f64() * 1e3);
        }
        spread("atlayınca doğru kare", waits);
        editor.finish();
    }
}
