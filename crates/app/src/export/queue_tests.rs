//! The list of videos, operated like a user does it.

use std::{cell::RefCell, rc::Rc, thread};

use sekans_config::ProjectConfig;
use sekans_export::ExportError;

use super::{
    tests::{Desk, Script, Step, desk, problem, rest, start, video, wait},
    *,
};
use crate::screen::Screen;

fn game(seed: u64) -> Content {
    Content::Game(Box::new(ProjectConfig {
        seed,
        ..Default::default()
    }))
}

fn row(seed: u64) -> String {
    format!("Top Katlama, şans numarası {seed}")
}

/// Games with the lucky numbers 1, 2, ... of which the first one is already being made.
fn queued(count: u64) -> (Screen<Desk>, Script) {
    let (mut screen, script) = desk();
    screen
        .state
        .exports
        .enqueue((1..=count).map(game).collect());
    wait(&mut screen, &format!("Sıra: 0 / {count}"), true);
    (screen, script)
}

fn started(script: &Script) -> Vec<u64> {
    let started = script.started.lock().unwrap();
    started.iter().map(|config| config.seed).collect()
}

fn open_list(screen: &mut Screen<Desk>, name: &str) {
    screen.click(name);
    screen.frame(vec![]);
    screen.frame(vec![]);
}

/// Uses the button in the row of this game.
fn click_in(screen: &mut Screen<Desk>, seed: u64, button: &str) {
    screen.click_at(place_in(screen, seed, button));
}

fn place_in(screen: &Screen<Desk>, seed: u64, button: &str) -> egui::Pos2 {
    let y = screen.bounds(&row(seed)).center().y;
    let controls = screen.controls();
    let mut places = controls.iter().filter(|(name, _)| name == button);
    let place = places.find(|(_, place)| (place.center().y - y).abs() < 8.0);
    place.expect(button).1.center()
}

/// Whether the window closes by itself before long, maybe already in the last frame.
fn is_closed(screen: &mut Screen<Desk>) -> bool {
    (0..2000).any(|_| {
        let is_closed = screen.commands.contains(&ViewportCommand::Close);
        if !is_closed {
            thread::sleep(Duration::from_millis(2));
            screen.frame(vec![]);
        }
        is_closed
    })
}

fn shared_problem() -> Step {
    Step::End(Err(ExportError::ToolNotFound("ffmpeg".into()).into()))
}

#[test]
fn videos_are_made_in_order_and_a_failed_one_is_skipped() {
    let (mut screen, script) = queued(3);
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Sıra: 1 / 3", true);
    script.send(Step::End(Err(problem("Bozuk dosya."))));
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "2 video hazır, 1'i üretilemedi", true);
    assert_eq!(started(&script), [1, 2, 3]);
    assert!(!screen.state.exports.is_running());

    open_list(&mut screen, "Listeyi göster");
    assert!(screen.shows("Bozuk dosya."));
    assert!(screen.shows("2 / 3 video hazır, 1 üretilemedi."));
    click_in(&mut screen, 2, "Yeniden dene");
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "3 / 3 video hazır.", true);
    assert_eq!(started(&script), [1, 2, 3, 2]);
    click_in(&mut screen, 1, "Videoyu aç");
    let missing = "Video yerinde yok; taşınmış veya silinmiş olabilir.";
    wait(&mut screen, missing, true);
    assert_eq!(screen.state.news.last(), Some(&News::Opened));
    screen.click("Bitenleri temizle");
    screen.frame(vec![]);
    assert!(!screen.state.exports.has_strip());
}

#[test]
fn a_problem_of_every_video_pauses_the_list_with_one_message() {
    let (mut screen, script) = queued(3);
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Sıra: 1 / 3", true);
    script.send(shared_problem());
    wait(&mut screen, "Sıra duraklatıldı", true);
    for _ in 0..5 {
        screen.frame(vec![]);
    }
    assert_eq!(started(&script), [1, 2], "the third one is not tried");
    screen.click("Komutu kopyala");
    assert!(screen.copied.as_deref().unwrap().contains("FFmpeg"));
    // It is tried again, and before the others.
    screen.click("Sürdür");
    script.send(Step::End(Ok(video())));
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "3 video hazır", true);
    assert_eq!(started(&script), [1, 2, 2, 3]);
}

#[test]
fn cancelling_only_concerns_the_video_that_is_made() {
    let (mut screen, script) = queued(3);
    rest(&mut screen, "İptal");
    let place = screen.bounds("İptal").center();
    screen.click("İptal");
    for _ in 0..2000 {
        if started(&script).len() == 2 {
            break;
        }
        thread::sleep(Duration::from_millis(2));
        screen.frame(vec![]);
    }
    // The second click of a double click does not reach the next video.
    assert!(screen.is_disabled("İptal"));
    screen.click_at(place);
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(5));
        screen.frame(vec![]);
    }
    assert_eq!(started(&script), [1, 2]);
    let said = "Bu video iptal edildi; sıradaki videoya geçildi.".to_owned();
    assert_eq!(screen.state.news, [News::Say(said)]);
    script.send(Step::End(Ok(video())));
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "2 video hazır, 1'i iptal edildi", true);
}

#[test]
fn a_pause_lets_the_video_finish_and_holds_back_the_next() {
    let (mut screen, script) = queued(3);
    open_list(&mut screen, "Sıra: 0 / 3");
    screen.double_click_at(screen.bounds("Duraklat").center());
    screen.frame(vec![]);
    let note = "Duraklatıldı: üretilen video bitecek, sıradaki başlamayacak.";
    assert!(screen.shows(note) && screen.state.exports.is_running());
    script.send(Step::End(Ok(video())));
    let note = "Duraklatıldı: “Sürdür”e basınca bekleyenler üretilir.";
    wait(&mut screen, note, true);
    assert_eq!(started(&script), [1]);
    screen.click("Kapat");
    screen.frame(vec![]);
    assert!(screen.shows("Bekleyen 2 video, “Sürdür”e basınca üretilir."));

    // A single video goes first, and the pause stays.
    let seed = screen.state.session.config().seed;
    rest(&mut screen, NAME);
    screen.click(NAME);
    wait(&mut screen, "İptal", true);
    assert_eq!(started(&script), [1, seed]);
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Sıra: 2 / 4", true);
    wait(&mut screen, "Sürdür", true);
    screen.click("Sürdür");
    screen.frame(vec![]);
    assert_eq!(started(&script), [1, seed, 2]);
}

#[test]
fn waiting_videos_are_moved_and_removed() {
    let (mut screen, script) = queued(5);
    open_list(&mut screen, "Sıra: 0 / 5");
    assert!(screen.shows("0 / 5 video hazır. Toplam kalan süre hesaplanıyor."));
    click_in(&mut screen, 5, "Yukarı");
    click_in(&mut screen, 2, "Aşağı");
    // Now 3, 2, 5, 4. The second click of a double click hits the row that moved up.
    let place = place_in(&screen, 2, "Sil");
    screen.double_click_at(place);
    screen.frame(vec![]);
    assert!(!screen.shows(&row(2)) && screen.shows(&row(5)));
    for _ in 0..4 {
        script.send(Step::End(Ok(video())));
    }
    wait(&mut screen, "4 / 4 video hazır.", true);
    assert_eq!(started(&script), [1, 3, 5, 4]);
}

#[test]
fn everything_that_waits_is_removed_after_a_question() {
    let (mut screen, script) = queued(4);
    open_list(&mut screen, "Sıra: 0 / 4");
    let question = "Bekleyen 3 video sıradan silinsin mi? Bu geri alınamaz.";
    for answer in ["Hayır", "Evet, sil"] {
        screen.click("Bekleyenleri sil");
        wait(&mut screen, question, true);
        screen.click(answer);
        wait(&mut screen, question, false);
        assert_eq!(screen.shows(&row(3)), answer == "Hayır");
    }
    assert!(screen.state.exports.is_running());
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "1 / 1 video hazır.", true);
    assert_eq!(started(&script), [1]);
}

#[test]
fn the_menu_adds_games_with_numbers_of_their_own() {
    let (mut screen, script) = desk();
    let original = screen.state.session.config().clone();
    let choose = |screen: &mut Screen<Desk>, name: &str| {
        screen.click(QUEUE_NAME);
        screen.frame(vec![]);
        screen.click(name);
        screen.frame(vec![]);
        screen.frame(vec![]);
    };
    choose(&mut screen, "Bu oyunu ekle");
    choose(&mut screen, "5 farklı numarayla ekle");
    choose(&mut screen, "10 farklı numarayla ekle");
    let said = "10 video farklı şans numaralarıyla sıraya eklendi. Ayarları değiştirebilirsin; \
                sıradakileri etkilemez.";
    let said = News::Say(said.to_owned());
    assert_eq!(screen.state.news.last(), Some(&said));

    // What is changed now does not get into them.
    let mut other = original.clone();
    other.texts.title = "Başka".to_owned();
    screen.state.session.replace(other);
    for _ in 0..16 {
        script.send(Step::End(Ok(video())));
    }
    wait(&mut screen, "16 video hazır", true);
    let started = script.started.lock().unwrap();
    assert_eq!(started[0], original);
    let seeds: std::collections::HashSet<_> = started.iter().map(|config| config.seed).collect();
    assert_eq!(seeds.len(), 16);
    for config in started.iter() {
        let mut config = config.clone();
        config.seed = original.seed;
        assert_eq!(config, original);
    }
}

#[test]
fn a_single_video_joins_the_list_that_begins_after_it() {
    let (mut screen, script) = desk();
    start(&mut screen);
    assert!(!screen.shows("Sıra: 0 / 1"), "looks as it always did");
    assert_eq!(screen.state.exports.enqueue(vec![game(1)]), 1);
    wait(&mut screen, "Sıra: 0 / 2", true);
    script.send(Step::End(Ok(video())));
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "2 video hazır", true);

    // Finished videos make room for the next single one, as the last result always did.
    start(&mut screen);
    assert!(!screen.shows("Sıra: 2 / 3"));
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Video hazır", true);
}

#[test]
fn closing_tells_what_would_get_lost() {
    let (mut screen, script) = queued(5);
    let is_kept = |screen: &Screen<Desk>| {
        let commands = &screen.commands;
        commands.contains(&ViewportCommand::CancelClose)
    };
    screen.close();
    assert!(is_kept(&screen));
    let question = "Sırada 4 video daha var; kapatırsan üretilmezler.";
    wait(&mut screen, question, true);
    assert!(screen.shows("Video hâlâ üretiliyor"));
    screen.click("Üretime devam et");
    wait(&mut screen, question, false);

    // Paused, nothing runs, but there is still something to lose.
    screen.state.exports.queue.pause();
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Sürdür", true);
    screen.close();
    assert!(is_kept(&screen));
    let question = "Sırada 4 video var; kapatırsan üretilmezler.";
    wait(&mut screen, question, true);
    screen.press(egui::Key::Enter);
    wait(&mut screen, question, false);
    screen.click("Sürdür");
    wait(&mut screen, "İptal", true);

    screen.close();
    wait(&mut screen, "Üretimi iptal edip kapat", true);
    screen.click("Üretimi iptal edip kapat");
    assert!(is_closed(&mut screen));
    assert_eq!(started(&script), [1, 2], "nothing follows");
    screen.close();
    assert!(!is_kept(&screen));
}

#[test]
fn a_problem_in_the_last_moment_does_not_keep_the_window_open() {
    // Fails only when it is cancelled.
    let produce = |_| -> Work {
        Box::new(|cancel, _| {
            while !cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(1));
            }
            Err(ExportError::ToolNotFound("ffmpeg".into()).into())
        })
    };
    let (mut screen, _script) = desk();
    screen.state.exports = Exports::with(produce, || {});
    screen.state.exports.enqueue(vec![game(1)]);
    wait(&mut screen, "Sıra: 0 / 1", true);
    screen.close();
    wait(&mut screen, "Üretimi iptal edip kapat", true);
    screen.click("Üretimi iptal edip kapat");
    assert!(is_closed(&mut screen));
}

#[test]
fn the_computer_stays_awake_exactly_while_videos_are_made() {
    let (mut screen, script) = desk();
    let told = Rc::new(RefCell::new(Vec::new()));
    let list = told.clone();
    screen.state.exports.awake = Awake::with(move |is_on| list.borrow_mut().push(is_on));
    screen.frame(vec![]);
    assert!(told.borrow().is_empty());

    // One request for the whole list.
    screen.state.exports.enqueue((1..=3).map(game).collect());
    wait(&mut screen, "Sıra: 0 / 3", true);
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Sıra: 1 / 3", true);
    assert_eq!(*told.borrow(), [true]);
    // The pause holds from the end of the video on.
    screen.state.exports.queue.pause();
    screen.frame(vec![]);
    assert_eq!(*told.borrow(), [true]);
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "Sürdür", true);
    assert_eq!(*told.borrow(), [true, false]);
    screen.click("Sürdür");
    screen.frame(vec![]);
    script.send(Step::End(Ok(video())));
    wait(&mut screen, "3 video hazır", true);
    assert_eq!(*told.borrow(), [true, false, true, false]);

    start(&mut screen);
    assert_eq!(told.borrow().last(), Some(&true));
    screen.click("İptal");
    wait(&mut screen, NAME, true);
    assert_eq!(told.borrow().last(), Some(&false));
}
