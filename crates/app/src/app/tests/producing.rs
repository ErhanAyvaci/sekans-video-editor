//! "Video üret" on both screens, operated like a user does it.

use std::sync::Arc;

use sekans_export::{ExportError, Stage};

use super::*;
use crate::{
    editor::project_tests::{FakeDisk, lossy, waiting, with_disk},
    export::{
        Content, NAME, QUEUE_NAME,
        tests::{Script, Step, video},
    },
};

const FIRST: &str = "Klip 1: Top Katlama, 0:10,00";

fn producing(size: egui::Vec2, page: Page, editor: Editor) -> (Screen<Whole>, Script) {
    let mut screen = whole(size, page, editor);
    let (exports, script) = export::tests::scripted();
    screen.state.controls.exports = exports;
    screen.frame(vec![]);
    (screen, script)
}

fn wait_until_gone(screen: &mut Screen<Whole>, text: &str) {
    for _ in 0..2000 {
        if !screen.shows(text) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
        screen.frame(vec![]);
    }
    panic!("still there: {text}");
}

fn start(screen: &mut Screen<Whole>) {
    for _ in 0..3 {
        screen.frame(vec![]);
    }
    screen.click(NAME);
    wait_for(screen, "İptal");
    screen.frame(vec![]);
}

fn open(screen: &mut Screen<Whole>, page: &str) {
    screen.click(page);
    screen.frame(vec![]);
}

/// Points at it until its explanation is there.
fn explains(screen: &mut Screen<Whole>, name: &str, text: &str) -> bool {
    let place = screen.bounds(name).center();
    screen.frame(vec![egui::Event::PointerMoved(place)]);
    // It has to rest there for a moment.
    for _ in 0..6 {
        screen.frame(vec![]);
    }
    let is_there = screen.shows(text);
    screen.frame(vec![egui::Event::PointerGone]);
    is_there
}

#[test]
fn a_project_becomes_a_video_while_it_is_edited() {
    let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::filled());
    screen.state.editor.toggle();
    screen.frame(vec![]);
    assert!(screen.shows("Duraklat"));
    start(&mut screen);
    assert!(screen.shows("Oynat"), "the preview stands still");
    assert!(screen.shows("Hazırlanıyor") && !screen.shows(NAME));
    let original = screen.state.editor.project().clone();
    assert_eq!(
        *script.projects.lock().unwrap(),
        std::slice::from_ref(&original)
    );
    assert!(script.started.lock().unwrap().is_empty());

    // What is changed now is for the next video.
    script.report(Stage::Video, 450, Some(900));
    wait_for(&mut screen, "%50");
    assert!(screen.shows("Düzenlemeye devam edebilirsin; bu videoyu etkilemez."));
    screen.click("Yazı ekle");
    assert_ne!(*screen.state.editor.project(), original);
    screen.frame(vec![]);
    let note = "Video, “Video üret”e bastığın andaki hâliyle üretiliyor; sonraki düzenlemeler \
                girmez.";
    assert!(screen.shows(note));

    // It goes on while the other screen is open.
    open(&mut screen, "Üret");
    assert!(screen.shows("%50") && screen.shows("İptal") && !screen.shows(NAME));
    let note = "“Düzenle” ekranındaki projenin videosu. Ayarları değiştirebilirsin.";
    assert!(screen.shows(note));
    script.send(Step::End(Ok(video())));
    wait_for(&mut screen, "Video hazır");
    open(&mut screen, "Düzenle");
    assert!(screen.shows("Video hazır"));
    assert_eq!(*script.projects.lock().unwrap(), [original]);
    screen.click("Replikleri kopyala");
    screen.frame(vec![]);
    assert!(screen.shows("Replikler kopyalandı."));
    // The next change takes the message away.
    screen.click("Yazı ekle");
    screen.frame(vec![]);
    assert!(!screen.shows("Replikler kopyalandı."));
    screen.click("Kapat");
    screen.frame(vec![]);
    assert!(!screen.shows("Video hazır"));

    // The next video has the changes.
    start(&mut screen);
    let projects = script.projects.lock().unwrap();
    assert_eq!(projects.len(), 2);
    assert_eq!(projects[1], *screen.state.editor.project());
}

#[test]
fn one_screen_cancels_what_the_other_one_started() {
    for (from, to, message) in [
        (
            "Üret",
            "Düzenle",
            "“Üret” ekranındaki oyunun videosu. Düzenlemeye devam edebilirsin.",
        ),
        (
            "Düzenle",
            "Üret",
            "“Düzenle” ekranındaki projenin videosu. Ayarları değiştirebilirsin.",
        ),
    ] {
        let page = if from == "Üret" {
            Page::Produce
        } else {
            Page::Edit
        };
        let (mut screen, script) = producing(WINDOW_SIZE, page, editor::tests::filled());
        // The second click of a double click does not cancel.
        let place = screen.bounds(NAME).center();
        screen.click(NAME);
        screen.click_at(place);
        assert!(screen.state.controls.exports.is_running());
        open(&mut screen, to);
        assert!(screen.shows(message));
        assert!(explains(
            &mut screen,
            "İptal",
            "Üretimi durdurur; yarım dosya bırakmaz."
        ));
        screen.click("İptal");
        wait_for(&mut screen, NAME);
        assert!(screen.shows("Video üretimi iptal edildi; yarım dosya bırakılmadı."));
        let count = script.started.lock().unwrap().len() + script.projects.lock().unwrap().len();
        assert_eq!(count, 1);
    }
}

#[test]
fn the_button_tells_why_a_project_cannot_become_a_video() {
    for (editor, reason) in [
        (editor::tests::editor(), "Önce bir klip ekle."),
        (
            lossy(),
            "Projedeki bir dosya bulunamadı. Önce “Dosyayı bul”a basıp yerini göster.",
        ),
        (waiting(), "Proje açılıyor; açılınca video üretebilirsin."),
    ] {
        let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, editor);
        if reason.contains("Dosyayı bul") {
            wait_for(&mut screen, "Dosyayı bul");
        }
        assert!(screen.is_disabled(NAME), "{reason}");
        assert!(explains(&mut screen, NAME, reason), "{reason}");
        screen.click(NAME);
        screen.frame(vec![]);
        assert!(script.projects.lock().unwrap().is_empty());
    }
    let (mut screen, _script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::filled());
    assert!(!screen.is_disabled(NAME));
    let help = "Bu projedeki klipleri, yazıları ve sesleri birleştirip tek bir MP4 üretir; \
                Videolar içindeki Sekans klasörüne koyar.";
    assert!(explains(&mut screen, NAME, help));
}

#[test]
fn an_export_can_be_cancelled_while_a_project_opens() {
    let (mut screen, _script) = producing(WINDOW_SIZE, Page::Produce, waiting());
    start(&mut screen);
    open(&mut screen, "Düzenle");
    assert!(screen.is_disabled("Yazı ekle") && !screen.is_disabled("İptal"));
    screen.click("İptal");
    wait_for(&mut screen, NAME);
}

#[test]
fn what_is_being_typed_gets_into_the_video() {
    let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::filled());
    let select_all = |screen: &mut Screen<Whole>| screen.press_with(Modifiers::COMMAND, Key::A);
    let write = |screen: &mut Screen<Whole>, text: &str| {
        screen.frame(vec![egui::Event::Text(text.to_owned())]);
    };
    // A text and a time, each still in its field when the button is used.
    screen.click("Yazı: Kaç top olacak?, 0:04,00");
    let field = screen.all_bounds(egui::accesskit::Role::MultilineTextInput)[0];
    screen.click_at(field.center());
    select_all(&mut screen);
    write(&mut screen, "Sonuna kadar izle");
    start(&mut screen);
    assert_eq!(
        script.projects.lock().unwrap()[0].texts()[0].text,
        "Sonuna kadar izle"
    );
    screen.click("İptal");
    wait_for(&mut screen, NAME);

    screen.click(FIRST);
    // The end of the clip is the only box with this time.
    screen.click("0:10,00");
    select_all(&mut screen);
    write(&mut screen, "0:07,30");
    assert_eq!(screen.state.editor.project().clips()[0].end, 600);
    start(&mut screen);
    let projects = script.projects.lock().unwrap();
    assert_eq!(projects[1].clips()[0].end, 450);
    assert_eq!(projects[1], *screen.state.editor.project());
}

#[test]
fn a_file_that_is_gone_leads_to_the_button_that_finds_it() {
    let disk: Arc<FakeDisk> = Arc::default();
    let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, with_disk(&disk));
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(2));
        screen.frame(vec![]);
    }
    assert!(!screen.shows("Dosyayı bul"));
    start(&mut screen);
    disk.files.lock().unwrap().clear();
    let problem = ExportError::Crashed("driver".to_owned());
    script.send(Step::End(Err(problem.into())));
    wait_for(&mut screen, "Video üretilemedi");
    wait_for(&mut screen, "Dosyayı bul");
    assert!(screen.is_disabled(NAME));
}

#[test]
fn closing_asks_on_the_editor_as_well() {
    let (mut screen, _script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::filled());
    start(&mut screen);
    screen.close();
    assert!(
        screen
            .commands
            .contains(&egui::ViewportCommand::CancelClose)
    );
    wait_for(&mut screen, "Video hâlâ üretiliyor");
    screen.click("Üretime devam et");
    wait_until_gone(&mut screen, "Video hâlâ üretiliyor");
    assert!(screen.state.controls.exports.is_running());
}

fn long_problem() -> Step {
    Step::End(Err(ExportError::ToolNotFound("ffmpeg".into()).into()))
}

#[test]
fn the_strip_leaves_room_in_the_smallest_window() {
    let (mut screen, script) = producing(MIN_WINDOW_SIZE, Page::Edit, editor::tests::filled());
    let inside = egui::Rect::from_min_size(egui::Pos2::ZERO, MIN_WINDOW_SIZE)
        .shrink(f32::from(theme::GAP) - 0.5);
    let check = |screen: &Screen<Whole>, row: &[&str]| {
        let places: Vec<_> = row.iter().map(|name| screen.bounds(name)).collect();
        for pair in places.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{row:?} {pair:?}");
        }
        for name in ["Oynat", "Sığdır", "Oynatma imleci", FIRST] {
            assert!(inside.contains_rect(screen.bounds(name)), "{name}");
        }
        for place in &places {
            assert!(inside.contains_rect(*place), "{row:?} {place:?}");
        }
        // The stage and its frame.
        let bottom = places
            .iter()
            .map(|place| place.bottom())
            .fold(0.0, f32::max);
        let room = screen.bounds("Oynat").top() - bottom;
        assert!(room >= 120.0, "{row:?}: {room}");
    };
    let row_of = |screen: &Screen<Whole>| screen.bounds(FIRST).top();
    let before = row_of(&screen);
    start(&mut screen);
    script.report(Stage::Video, 10_820, Some(11_950));
    wait_for(&mut screen, "%90");
    check(
        &screen,
        &[
            "Video üretiliyor",
            "%90",
            "Video üretimi",
            "Kalan süre hesaplanıyor",
        ],
    );
    let more = "Kare 10820 / 11950\nDüzenlemeye devam edebilirsin; bu videoyu etkilemez.";
    assert!(explains(&mut screen, "Kalan süre hesaplanıyor", more));
    assert_eq!(row_of(&screen), before, "the timeline keeps its place");

    script.send(Step::End(Ok(video())));
    wait_for(&mut screen, "Video hazır");
    let row = [
        "Video hazır",
        "0:31",
        "Videoyu aç",
        "Klasörü göster",
        "Replikler",
        "top-katlama_2026-12-22_001.mp4",
        "Kapat",
    ];
    check(&screen, &row);
    screen.click("Replikler");
    screen.frame(vec![]);
    screen.click("Replikleri göster");
    screen.frame(vec![]);
    assert!(screen.shows(video().script.trim_end()));
    assert!(inside.contains_rect(screen.bounds("Oynat")));

    start(&mut screen);
    script.send(long_problem());
    wait_for(&mut screen, "Video üretilemedi");
    let failed = ["Video üretilemedi", "Tamamını göster", "Kapat"];
    check(&screen, &failed);
    assert!(!screen.shows("Komutu kopyala"));
    screen.click("Tamamını göster");
    screen.frame(vec![]);
    assert!(screen.shows("Komutu kopyala"));
    assert!(inside.contains_rect(screen.bounds("Oynat")));
    screen.click("Kısalt");
    screen.frame(vec![]);
    check(&screen, &failed);
}

/// Uses the button of the list that belongs to this row.
fn click_in_row(screen: &mut Screen<Whole>, row: &str, button: &str) {
    let y = screen.bounds(row).center().y;
    let controls = screen.controls();
    let mut places = controls.iter().filter(|(name, _)| name == button);
    let place = places.find(|(_, place)| (place.center().y - y).abs() < 8.0);
    screen.click_at(place.expect(button).1.center());
}

/// Settings that can be told apart.
fn game(seed: u64) -> Content {
    Content::Game(Box::new(ProjectConfig {
        seed,
        ..Default::default()
    }))
}

fn name(seed: u64) -> String {
    format!("Top Katlama, şans numarası {seed}")
}

#[test]
fn a_project_is_queued_once_and_does_not_change_any_more() {
    let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::filled());
    screen.frame(vec![]);
    let place = screen.bounds(QUEUE_NAME).center();
    screen.double_click_at(place);
    screen.frame(vec![]);
    wait_for(&mut screen, "Sıra: 0 / 1");
    let said = "Proje şu anki hâliyle sıraya eklendi. Düzenlemeye devam edebilirsin; sıradakini \
                etkilemez.";
    assert!(screen.shows(said));

    let original = screen.state.editor.project().clone();
    screen.click(QUEUE_NAME);
    wait_for(&mut screen, "Sıra: 0 / 2");
    screen.click("Yazı ekle");
    assert_ne!(*screen.state.editor.project(), original);
    for _ in 0..2 {
        script.send(Step::End(Ok(video())));
    }
    wait_for(&mut screen, "2 video hazır");
    let projects = script.projects.lock().unwrap();
    assert_eq!(*projects, [original.clone(), original]);
}

#[test]
fn what_cannot_be_a_video_cannot_be_queued() {
    let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::editor());
    assert!(screen.is_disabled(QUEUE_NAME));
    assert!(explains(&mut screen, QUEUE_NAME, "Önce bir klip ekle."));
    let mut config = ProjectConfig::default();
    ball_mut(&mut config).ball_radius = 18.0;
    screen.state.controls.session.replace(config);
    open(&mut screen, "Üret");
    assert!(screen.is_disabled(QUEUE_NAME));
    let reason = "Önce soldaki “düzeltilmeli” yazan bölümdeki ayarları düzelt.";
    assert!(explains(&mut screen, QUEUE_NAME, reason));
    assert!(script.started.lock().unwrap().is_empty());
}

#[test]
fn the_list_fits_into_the_smallest_window() {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, MIN_WINDOW_SIZE);
    let inside = window.shrink(f32::from(theme::GAP) - 0.5);
    for page in [Page::Produce, Page::Edit] {
        let (mut screen, script) = producing(MIN_WINDOW_SIZE, page, editor::tests::filled());
        // Lucky numbers with nine digits are the longest names.
        let first = 999_999_990;
        let exports = &mut screen.state.controls.exports;
        exports.enqueue((first..first + 8).map(game).collect());
        // Not 90: that is also the bounce in the settings.
        script.report(Stage::Video, 10_900, Some(11_950));
        wait_for(&mut screen, "%91");
        let row = |screen: &Screen<Whole>, names: &[&str]| {
            let places: Vec<_> = names.iter().map(|name| screen.bounds(name)).collect();
            for pair in places.windows(2) {
                assert!(pair[0].right() <= pair[1].left(), "{names:?} {pair:?}");
            }
            for place in places {
                assert!(inside.contains_rect(place), "{names:?} {place:?}");
            }
        };
        let list = "Sıra: 0 / 8";
        if page == Page::Edit {
            let rest = "Kalan süre hesaplanıyor";
            row(
                &screen,
                &["Video üretiliyor", "%91", "Video üretimi", rest, list],
            );
            for name in ["Oynat", "Sığdır", FIRST] {
                assert!(inside.contains_rect(screen.bounds(name)), "{name}");
            }
        } else {
            assert!(inside.contains_rect(screen.bounds(list)));
        }
        screen.click(list);
        screen.frame(vec![]);
        screen.frame(vec![]);
        row(&screen, &["Sıra", "Duraklat"]);
        row(&screen, &["Üretiliyor %91", &name(first)]);
        row(
            &screen,
            &["Bekliyor", &name(first + 1), "Yukarı", "Aşağı", "Sil"],
        );
        row(&screen, &["Kapat", "Bitenleri temizle", "Bekleyenleri sil"]);

        // Paused, with the longest message.
        script.send(long_problem());
        wait_for(&mut screen, "Sürdür");
        assert!(screen.shows("Komutu kopyala"));
        row(&screen, &["Kapat", "Bitenleri temizle", "Bekleyenleri sil"]);
        screen.click("Kapat");
        screen.frame(vec![]);
        row(&screen, &["Sıra duraklatıldı", list, "Sürdür"]);
        if page == Page::Edit {
            row(&screen, &[list, "Tamamını göster", "Sürdür"]);
            assert!(inside.contains_rect(screen.bounds("Oynat")));
        }
    }
}

#[test]
fn a_missing_file_only_stops_its_own_video() {
    let (mut screen, script) = producing(WINDOW_SIZE, Page::Edit, editor::tests::filled());
    let project = Content::Project(Box::new(screen.state.editor.project().clone()));
    let exports = &mut screen.state.controls.exports;
    exports.enqueue(vec![game(1), project, game(2)]);
    script.send(Step::End(Ok(video())));
    script.send(Step::End(Err(crate::export::tests::problem("Dosya yok."))));
    script.send(Step::End(Ok(video())));
    wait_for(&mut screen, "2 video hazır, 1'i üretilemedi");
    assert_eq!(script.started.lock().unwrap().len(), 2);
    screen.click("Listeyi göster");
    screen.frame(vec![]);
    screen.frame(vec![]);
    assert!(screen.shows("Dosya yok."));
    click_in_row(&mut screen, "Üretilemedi", "Yeniden dene");
    script.send(Step::End(Ok(video())));
    wait_for(&mut screen, "3 / 3 video hazır.");
    screen.click("Kapat");
    screen.frame(vec![]);
    assert!(screen.shows("3 video hazır"));
    // The message goes away like that of a single video.
    screen.click("Kapat");
    screen.frame(vec![]);
    assert!(!screen.state.controls.exports.has_strip());
}

/// Writes pictures of the list of videos to the folder in `SEKANS_TEST_PICTURE_FOLDER`.
#[test]
#[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
fn pictures_of_the_queue() {
    let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
    let folder = std::path::PathBuf::from(folder);
    let gpu = sekans_render::Gpu::headless().unwrap();
    for (size, suffix) in [(WINDOW_SIZE, ""), (MIN_WINDOW_SIZE, "-en-kucuk")] {
        let save = |screen: &Screen<Whole>, name: &str| {
            let path = folder.join(format!("{name}{suffix}.png"));
            screen.save_picture(&gpu, size.y, &path);
        };
        let (mut screen, script) = producing(size, Page::Produce, editor::tests::filled());
        save(&screen, "1-bos");
        screen.click(QUEUE_NAME);
        screen.frame(vec![]);
        save(&screen, "2-menu");
        screen.press(Key::Escape);
        let project = Content::Project(Box::new(screen.state.editor.project().clone()));
        let mut contents: Vec<_> = (1..=9).map(|seed| game(seed * 98_765_432)).collect();
        contents.insert(1, project);
        screen.state.controls.exports.enqueue(contents);
        script.send(Step::End(Ok(video())));
        let message = "“tatil.mp4” (2. klip) bulunamadı; taşınmış, silinmiş veya adı değişmiş \
                       olabilir. “Düzenle” ekranında “Dosyayı bul”a basıp yerini göster.";
        script.send(Step::End(Err(crate::export::tests::problem(message))));
        script.report(Stage::Video, 820, Some(1950));
        wait_for(&mut screen, "%42");
        save(&screen, "3-serit");
        open(&mut screen, "Düzenle");
        save(&screen, "4-serit-duzenle");
        open(&mut screen, "Üret");
        screen.click("Sıra: 1 / 10");
        screen.frame(vec![]);
        screen.frame(vec![]);
        save(&screen, "5-liste");
        screen.click("Bekleyenleri sil");
        screen.frame(vec![]);
        save(&screen, "6-silme-sorusu");
        screen.click("Hayır");
        screen.frame(vec![]);
        screen.click("Duraklat");
        screen.frame(vec![]);
        save(&screen, "7-duraklatildi");
        screen.click("Sürdür");
        script.send(long_problem());
        wait_for(&mut screen, "Sürdür");
        save(&screen, "8-ortak-hata-liste");
        screen.click("Kapat");
        screen.frame(vec![]);
        save(&screen, "9-ortak-hata");
        open(&mut screen, "Düzenle");
        save(&screen, "10-ortak-hata-duzenle");
        screen.close();
        wait_for(&mut screen, "Sırada video var");
        save(&screen, "11-kapatma-sorusu");
        screen.click("Vazgeç");
        screen.frame(vec![]);
        screen.click("Sürdür");
        for _ in 0..8 {
            script.send(Step::End(Ok(video())));
        }
        wait_for(&mut screen, "9 video hazır, 1'i üretilemedi");
        save(&screen, "12-ozet-duzenle");
        open(&mut screen, "Üret");
        save(&screen, "13-ozet");
    }
}

/// Writes pictures of the export to the folder in `SEKANS_TEST_PICTURE_FOLDER`.
#[test]
#[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
fn pictures_of_producing_a_project() {
    let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
    let folder = std::path::PathBuf::from(folder);
    let gpu = sekans_render::Gpu::headless().unwrap();
    for (size, suffix) in [(WINDOW_SIZE, ""), (MIN_WINDOW_SIZE, "-en-kucuk")] {
        let save = |screen: &Screen<Whole>, name: &str| {
            let path = folder.join(format!("{name}{suffix}.png"));
            screen.save_picture(&gpu, size.y, &path);
        };
        let (mut screen, script) = producing(size, Page::Edit, editor::tests::filled());
        start(&mut screen);
        script.report(Stage::Video, 380, Some(900));
        wait_for(&mut screen, "%42");
        save(&screen, "1-ilerleme");
        open(&mut screen, "Üret");
        save(&screen, "2-ilerleme-uret-ekraninda");
        open(&mut screen, "Düzenle");
        script.send(Step::End(Ok(video())));
        wait_for(&mut screen, "Video hazır");
        save(&screen, "3-sonuc");
        if screen.shows("Replikler") {
            screen.click("Replikler");
            screen.frame(vec![]);
            save(&screen, "3-sonuc-menu");
        }
        screen.click("Replikleri göster");
        screen.frame(vec![]);
        save(&screen, "4-replikler");
        for (name, message) in [
            (
                "5-hata",
                "“tatil.mp4” (2. klip) bulunamadı; taşınmış, silinmiş veya adı değişmiş olabilir. \
                 “Düzenle” ekranında “Dosyayı bul”a basıp yerini göster.",
            ),
            ("6-uzun-hata", ""),
        ] {
            start(&mut screen);
            script.send(if message.is_empty() {
                long_problem()
            } else {
                Step::End(Err(crate::export::tests::problem(message)))
            });
            wait_for(&mut screen, "Video üretilemedi");
            save(&screen, name);
            if screen.shows("Tamamını göster") {
                screen.click("Tamamını göster");
                screen.frame(vec![]);
                screen.frame(vec![]);
                save(&screen, &format!("{name}-acik"));
            }
        }
        let (mut screen, _script) = producing(size, Page::Produce, editor::tests::editor());
        start(&mut screen);
        open(&mut screen, "Düzenle");
        save(&screen, "7-bos-proje-ve-oyunun-videosu");
    }
}
