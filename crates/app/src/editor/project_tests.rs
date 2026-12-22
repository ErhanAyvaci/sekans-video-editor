//! Projects on disk and missing files, operated like a user does it.

use std::{collections::BTreeMap, path::Path, sync::Mutex};

use eframe::egui::{Event, Key, Modifiers};
use sekans_export::CancelToken;
use sekans_project::{SoundLayer, Source, TextLayer};

use super::{tests::draw, *};
use crate::{screen::Screen, settings::store::tests::TestFolder};

/// A disk with these files and their lengths, and the next one the user chooses.
#[derive(Default)]
pub struct FakeDisk {
    pub files: Mutex<BTreeMap<PathBuf, u32>>,
    pub choice: Mutex<Option<PathBuf>>,
}

impl FakeDisk {
    fn put(&self, path: &str, frames: u32) {
        self.files.lock().unwrap().insert(path.into(), frames);
    }

    fn choose(&self, path: &str) {
        *self.choice.lock().unwrap() = Some(path.into());
    }
}

impl Files for FakeDisk {
    fn choose(&self, _: FileKind) -> Option<PathBuf> {
        self.choice.lock().unwrap().take()
    }

    fn inspect(&self, _: FileKind, path: &Path, _: &CancelToken) -> Result<u32, String> {
        let files = self.files.lock().unwrap();
        files
            .get(path)
            .copied()
            .ok_or("Dosya okunamadı.".to_owned())
    }

    fn exists(&self, path: &Path) -> bool {
        self.files.lock().unwrap().contains_key(path)
    }
}

pub fn editor_in(folder: &Path, disk: &Arc<FakeDisk>) -> Editor {
    let files: Arc<dyn Files> = disk.clone();
    Editor::new(files, Some(folder.to_owned()), tests::blind())
}

/// A few projects to look at. The last one has two games, two texts, a song and a voice.
pub fn fill(folder: &Path) {
    let mut project = tests::filled().desk.project().clone();
    project
        .add_text(TextLayer::new("Abone ol!", 200, 300))
        .unwrap();
    let hour = Duration::from_secs(3600);
    let long = "Çok uzun adı olan bir proje, listede sığmayınca kısalır";
    let names = ["Tatil videosu", long, "Kanal tanıtımı", "Yarım kalan"];
    for (name, hours) in names.into_iter().zip([0, 3, 50, 2000]) {
        project.name = name.to_owned();
        let mut json = project.to_json().unwrap();
        if hours == 2000 {
            json.truncate(100);
        }
        let path = folder.join(format!("{name}.json"));
        std::fs::write(&path, json).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        let then = std::time::SystemTime::now() - hours * hour;
        file.set_modified(then).unwrap();
    }
}

fn screen(folder: &TestFolder, disk: &Arc<FakeDisk>) -> Screen<Editor> {
    let mut screen = Screen::with_width(1280.0, editor_in(&folder.0, disk), draw);
    screen.set_height(1400.0);
    wait(&mut screen, "ready", |screen| {
        !screen.state.projects.is_waiting()
    });
    screen
}

fn wait(screen: &mut Screen<Editor>, what: &str, is_done: impl Fn(&Screen<Editor>) -> bool) {
    for _ in 0..6000 {
        if is_done(screen) {
            // A dialog needs a moment to find its place.
            screen.frame(vec![]);
            screen.frame(vec![]);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
        screen.frame(vec![]);
    }
    panic!("never: {what}");
}

fn wait_for(screen: &mut Screen<Editor>, text: &str) {
    wait(screen, text, |screen| screen.shows(text));
}

fn wait_until_gone(screen: &mut Screen<Editor>, text: &str) {
    wait(screen, text, |screen| !screen.shows(text));
}

const SAVED: &str = "Proje kaydedildi.";

fn type_name(screen: &mut Screen<Editor>, name: &str) {
    screen.click_at(screen.center_of_text_field());
    screen.press_with(Modifiers::COMMAND, Key::A);
    screen.frame(vec![Event::Text(name.to_owned())]);
}

/// Clicks on nothing.
fn leave_field(screen: &mut Screen<Editor>) {
    screen.press(Key::Enter);
    screen.frame(vec![]);
}

fn files(folder: &TestFolder) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(&folder.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    names
}

#[test]
fn work_is_saved_by_itself_and_comes_back() {
    let folder = TestFolder::new();
    let disk = Arc::default();
    let mut first = screen(&folder, &disk);
    assert!(first.shows("Projen kendiliğinden kaydedilir."));
    first.click("Yazı ekle");
    wait_for(&mut first, SAVED);
    assert_eq!(files(&folder), ["Adsız proje.json"]);

    // Nothing is selected, so the name can be changed. Half a name makes no file.
    first.press(Key::Delete);
    first.click("Yazı ekle");
    first.click("Projeler");
    wait_for(&mut first, "Kapat");
    first.click("Kapat");
    first.state.desk.select(sekans_project::Item::Project);
    first.frame(vec![]);
    assert!(first.shows("“Adsız proje” adıyla kaydedildi."));
    type_name(&mut first, "Ta");
    std::thread::sleep(Duration::from_millis(700));
    first.frame(vec![Event::Text("til".to_owned())]);
    assert_eq!(files(&folder), ["Adsız proje.json"]);
    leave_field(&mut first);
    wait_for(&mut first, SAVED);
    assert_eq!(files(&folder), ["Tatil.json"]);

    // The last change is only written while closing.
    first.click("Yazı ekle");
    first.state.finish();
    let second = screen(&folder, &disk);
    assert!(second.shows(SAVED) && second.shows("Tatil"));
    assert_eq!(second.state.desk.project().texts().len(), 2);
    assert!(second.is_disabled("Geri al"));
}

#[test]
fn nothing_is_touched_before_the_editor_is_shown() {
    let folder = TestFolder::new();
    let path = folder.0.join("projeler");
    let mut editor = editor_in(&path, &Arc::default());
    assert!(!editor.projects.is_waiting());
    editor.finish();
    let mut screen = Screen::with_width(1280.0, editor_in(&path, &Arc::default()), draw);
    wait(&mut screen, "ready", |s| !s.state.projects.is_waiting());
    // Added and taken back: no file.
    screen.click("Yazı ekle");
    screen.press_with(Modifiers::COMMAND, Key::Z);
    screen.state.finish();
    assert!(!path.exists());
}

fn click_in_row(screen: &mut Screen<Editor>, name: &str, button: &str) {
    let row = screen.bounds(name).center().y;
    let controls = screen.controls();
    let mut buttons = controls.iter().filter(|(text, _)| text == button);
    let button = buttons.find(|(_, place)| (place.center().y - row).abs() < 16.0);
    screen.click_at(button.unwrap().1.center());
    screen.frame(vec![]);
}

#[test]
fn projects_are_opened_copied_and_deleted_in_their_dialog() {
    let folder = TestFolder::new();
    let mut screen = screen(&folder, &Arc::default());
    screen.click("Projeler");
    let empty = "Henüz kayıtlı proje yok. İlk klibi veya yazıyı eklediğinde projen burada görünür.";
    wait_for(&mut screen, empty);
    screen.click("Kapat");
    screen.frame(vec![]);
    assert!(!screen.shows("Kapat"));

    type_name(&mut screen, "Bir");
    leave_field(&mut screen);
    screen.click("Yazı ekle");
    // Changes that are not written yet are written before the other project comes.
    screen.click("Projeler");
    wait_for(&mut screen, "Bir");
    assert!(screen.is_disabled("Aç"), "it is open");
    screen.click("Yeni proje");
    wait_until_gone(&mut screen, "Kapat");
    assert_eq!(screen.state.desk.project().texts().len(), 0);
    screen.click("Yazı ekle");
    screen.click("Yazı ekle");
    wait_for(&mut screen, SAVED);
    assert_eq!(files(&folder), ["Adsız proje.json", "Bir.json"]);

    // The open one is the newest and the first; the other one can be opened.
    screen.click("Projeler");
    wait_for(&mut screen, "Bir");
    assert!(screen.bounds("Adsız proje").top() < screen.bounds("Bir").top());
    click_in_row(&mut screen, "Bir", "Aç");
    wait_until_gone(&mut screen, "Kapat");
    assert_eq!(screen.state.desk.project().name, "Bir");
    assert_eq!(screen.state.desk.project().texts().len(), 1);

    // A copy does not replace the open one.
    // Its name is not in the settings then.
    let text = screen.state.desk.project().texts()[0].id;
    screen.state.desk.select(sekans_project::Item::Text(text));
    screen.click("Projeler");
    wait_for(&mut screen, "Bir");
    click_in_row(&mut screen, "Bir", "Kopyasını oluştur");
    wait_for(&mut screen, "Bir kopyası");
    assert_eq!(screen.state.desk.project().name, "Bir");

    // Deleting asks first. After the open one an empty project comes.
    click_in_row(&mut screen, "Bir", "Sil");
    assert!(screen.shows("“Bir” silinsin mi? Bu geri alınamaz."));
    screen.click("Hayır");
    screen.frame(vec![]);
    assert_eq!(files(&folder).len(), 3);
    click_in_row(&mut screen, "Bir", "Sil");
    screen.click("Evet, sil");
    wait_until_gone(&mut screen, "Bir");
    assert_eq!(files(&folder), ["Adsız proje.json", "Bir kopyası.json"]);
    assert!(screen.state.desk.project().texts().is_empty());
    assert!(screen.shows("Kapat"), "the list stays");
}

#[test]
fn a_project_that_cannot_be_opened_is_listed_with_the_reason() {
    let folder = TestFolder::new();
    std::fs::write(folder.0.join("Yarım.json"), "{\"schema_version\": 1,").unwrap();
    std::fs::write(folder.0.join("son-acilan.txt"), "Yarım.json").unwrap();
    let mut screen = screen(&folder, &Arc::default());
    let notice = screen.state.projects.notice.clone().unwrap();
    assert!(notice.contains("Yarım") && screen.shows(&notice));
    screen.click("Tamam");
    screen.frame(vec![]);
    assert!(!screen.shows(&notice));
    screen.click("Projeler");
    wait_for(&mut screen, "Yarım");
    assert!(screen.is_disabled("Aç") && screen.is_disabled("Kopyasını oluştur"));
    assert!(!screen.is_disabled("Sil"));
    let reason = "Açılamıyor: Proje dosyası bozuk veya yarım kalmış (satır 1, sütun 21).";
    assert!(screen.shows(reason));
}

#[test]
fn two_windows_with_the_same_project_keep_both() {
    let folder = TestFolder::new();
    let disk = Arc::default();
    let mut first = screen(&folder, &disk);
    first.click("Yazı ekle");
    wait_for(&mut first, SAVED);
    let mut second = screen(&folder, &disk);
    first.click("Yazı ekle");
    wait_for(&mut first, SAVED);
    for _ in 0..2 {
        second.click("Yazı ekle");
    }
    wait_for(&mut second, SAVED);
    let notice = second.state.projects.notice.clone().unwrap();
    assert!(
        notice.contains("“Adsız proje 2”") && second.shows(&notice),
        "{notice}"
    );
    assert_eq!(files(&folder), ["Adsız proje 2.json", "Adsız proje.json"]);
    assert_eq!(first.state.projects.notice, None);
}

#[test]
fn a_failed_saving_stays_visible() {
    let folder = TestFolder::new();
    let path = folder.0.join("projeler");
    std::fs::write(&path, "").unwrap();
    let mut screen = Screen::with_width(1280.0, editor_in(&path, &Arc::default()), draw);
    screen.set_height(1400.0);
    wait(&mut screen, "ready", |s| !s.state.projects.is_waiting());
    screen.click("Yazı ekle");
    wait(&mut screen, "failed", |s| s.state.projects.has_failed());
    // Another problem does not hide it.
    screen.press(Key::S);
    let visuals = egui::Visuals::dark();
    let status = screen.state.projects.status(&visuals).0;
    assert!(
        status.starts_with("Proje kaydedilemedi: ") && screen.shows(&status),
        "{status}"
    );
    std::fs::remove_file(&path).unwrap();
    screen.click("Yazı ekle");
    wait_for(&mut screen, SAVED);
}

const VIDEO: &str = "C:\\Eski\\tatil.mp4";
const SONG: &str = "C:\\Eski\\şarkı.mp3";
const VOICE: &str = "D:\\Kayıt\\giriş.wav";

/// Three files, of which the first 300 frames are used.
pub fn with_files() -> Project {
    let mut project = Project::new("Dosyalı");
    let game = Source::Simulation(Arc::new(ProjectConfig::default()));
    project.add_clip(0, game, 400).unwrap();
    let source = Source::Video {
        path: VIDEO.to_owned(),
    };
    let id = project.add_clip(1, source, 600).unwrap();
    project.trim_clip(id, 100, 300).unwrap();
    project
        .add_text(TextLayer::new("Merhaba", 30, 200))
        .unwrap();
    for (kind, path) in [(SoundKind::Music, SONG), (SoundKind::Voice, VOICE)] {
        let sound = SoundLayer::new(kind, path, 300, 100);
        project.add_sound(sound).unwrap();
    }
    project
}

/// All of these files are there until the disk loses them.
pub fn with_disk(disk: &Arc<FakeDisk>) -> Editor {
    for path in [VIDEO, SONG, VOICE] {
        disk.put(path, 600);
    }
    let files: Arc<dyn Files> = disk.clone();
    let mut editor = Editor::new(files, None, tests::blind());
    editor.open(with_files());
    editor
}

/// Another project is about to take the place of this one.
pub fn waiting() -> Editor {
    let mut editor = tests::filled();
    editor.projects.pretend_to_wait();
    editor
}

/// All of these files are gone.
pub fn lossy() -> Editor {
    let mut editor = Editor::new(Arc::<FakeDisk>::default(), None, tests::blind());
    editor.open(with_files());
    editor
}

fn open(screen: &mut Screen<Editor>, project: Project) {
    screen.state.open(project);
    // The files are looked at in the background.
    wait(screen, "checked", |screen| screen.state.watch.is_quiet());
}

fn paths(screen: &Screen<Editor>) -> Vec<String> {
    let files = missing::used_files(screen.state.desk.project());
    files.into_iter().map(|file| file.path).collect()
}

fn wait_for_search(screen: &mut Screen<Editor>) {
    wait(screen, "found", |s| s.state.search.is_none());
    wait(screen, "checked", |s| s.state.watch.is_quiet());
}

#[test]
fn missing_files_are_marked_and_found_together() {
    let folder = TestFolder::new();
    let disk: Arc<FakeDisk> = Arc::default();
    let mut screen = screen(&folder, &disk);
    open(&mut screen, with_files());
    let banner = "Dosya bulunamadı: tatil.mp4 ve 2 dosya daha";
    assert!(screen.shows(banner));
    let clip = "Klip 2: Dosya bulunamadı: tatil.mp4, 0:03,20";
    assert!(screen.shows(clip) && screen.shows("Klip 1: Top Katlama, 0:06,40"));
    // The settings tell it, too.
    screen.click(clip);
    let notice = "Dosya bulunamadı: tatil.mp4\nTaşınmış, silinmiş veya adı değişmiş olabilir.";
    assert!(screen.shows(notice));

    // Closing the dialog changes nothing.
    screen.click("Dosyayı bul");
    wait_for_search(&mut screen);
    assert!(screen.shows(banner) && !screen.state.desk.can_undo());
    // Too short: up to frame 300 is used.
    disk.put("E:\\Yeni\\başka.mp4", 299);
    disk.choose("E:\\Yeni\\başka.mp4");
    screen.click("Dosyayı bul");
    wait_for_search(&mut screen);
    let problem = "“başka.mp4” çok kısa: 0:04,59 sürüyor; projede 0:05,00 anına kadar \
                   kullanılıyor. Daha uzun bir dosya seç.";
    assert!(screen.shows(problem));
    assert_eq!(paths(&screen), [VIDEO, SONG, VOICE]);

    // Long enough. The song from the same folder comes along, the voice from another one stays.
    for name in ["tatil 1.mp4", "şarkı.mp3", "giriş.wav"] {
        disk.put(&format!("E:\\Yeni\\{name}"), 300);
    }
    disk.choose("E:\\Yeni\\tatil 1.mp4");
    screen.click("Dosyayı bul");
    wait_for_search(&mut screen);
    let new = ["E:\\Yeni\\tatil 1.mp4", "E:\\Yeni\\şarkı.mp3", VOICE];
    assert_eq!(paths(&screen), new);
    assert!(screen.shows("Dosya bulunamadı: giriş.wav"));
    assert!(screen.shows("Klip 2: tatil 1.mp4, 0:03,20"));
    // One step back.
    screen.press_with(Modifiers::COMMAND, Key::Z);
    wait_for_search(&mut screen);
    assert_eq!(paths(&screen), [VIDEO, SONG, VOICE]);
    assert!(screen.shows(banner) && !screen.state.desk.can_undo());
}

#[test]
fn a_file_with_the_same_name_that_is_too_short_stays_missing() {
    let folder = TestFolder::new();
    let disk: Arc<FakeDisk> = Arc::default();
    let mut screen = screen(&folder, &disk);
    open(&mut screen, with_files());
    disk.put("E:\\tatil.mp4", 5000);
    disk.put("E:\\şarkı.mp3", 10);
    disk.choose("E:\\tatil.mp4");
    screen.click("Dosyayı bul");
    wait_for_search(&mut screen);
    assert_eq!(paths(&screen), ["E:\\tatil.mp4", SONG, VOICE]);
}

#[test]
fn files_are_looked_for_again_when_the_window_comes_to_the_front() {
    let folder = TestFolder::new();
    let disk: Arc<FakeDisk> = Arc::default();
    for path in [VIDEO, SONG, VOICE] {
        disk.put(path, 600);
    }
    let mut screen = screen(&folder, &disk);
    open(&mut screen, with_files());
    assert!(!screen.shows("Dosyayı bul"));
    disk.files.lock().unwrap().remove(Path::new(SONG));
    screen.frame(vec![]);
    assert!(!screen.shows("Dosyayı bul"), "not looked at all the time");
    screen.frame(vec![Event::WindowFocused(true)]);
    wait_for(&mut screen, "Dosya bulunamadı: şarkı.mp3");
    // It came back while the other screen was open.
    disk.put(SONG, 600);
    screen.state.leave();
    wait_until_gone(&mut screen, "Dosya bulunamadı: şarkı.mp3");
}
