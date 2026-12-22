//! "Video üret": the button, what the export is doing, and what became of it.

mod estimate;
mod job;
mod open;
mod produce;

use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use eframe::egui::{self, Button, Label, RichText, ScrollArea, TextStyle, ViewportCommand};
use sekans_config::ProjectConfig;
use sekans_export::{Progress, Stage};

use crate::{settings::session::Session, theme, trial};
use estimate::Estimate;
use job::{Failure, Job, Problem, Video, Work};
use open::Target;

pub const NAME: &str = "Video üret";
/// How often the numbers are renewed. A bar without numbers moves all the time and needs more.
const REFRESH: Duration = Duration::from_millis(100);
const REFRESH_MOVING: Duration = Duration::from_millis(33);
/// Seconds before the main button can be used again after its meaning changed. Otherwise a double
/// click would start and cancel, or cancel and start, and a click on "İptal" that comes just too
/// late would start another export.
const DOUBLE_CLICK: f64 = 0.6;
/// How long the closing window waits for a cancelled export before it may be closed anyway.
const PATIENCE: Duration = Duration::from_secs(10);
/// Highest part of the strip for the script or the details, in points.
const TEXT_HEIGHT: f32 = 96.0;
const QUESTION_WIDTH: f32 = 380.0;

/// Something for the rest of the window.
#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// The user watches the video now.
    Opened,
    /// A message about the last button.
    Say(&'static str),
}

enum State {
    Idle,
    Running(Box<Running>),
    Done {
        video: Video,
        shows_script: bool,
        problem: Option<String>,
    },
    Failed {
        problem: Problem,
        shows_detail: bool,
    },
}

struct Running {
    job: Job,
    /// The settings of this video.
    config: ProjectConfig,
    began: Instant,
    estimate: Estimate,
    is_cancelled: bool,
}

/// Whether the application is about to be closed while an export runs.
#[derive(Clone, Copy, PartialEq)]
enum Closing {
    No,
    Asking,
    /// Closes when the export has stopped.
    Waiting(Instant),
}

pub struct Exports {
    produce: Box<dyn Fn(ProjectConfig) -> Work>,
    wake: Arc<dyn Fn() + Send + Sync>,
    state: State,
    /// Frames until the export starts, once the button was used.
    wish: Option<u8>,
    closing: Closing,
    /// Time of the interface at which the main button got its meaning. `None` until it is drawn.
    button_since: Option<f64>,
    /// Whether the window must not come to the front.
    is_in_background: bool,
    news: Vec<News>,
    /// Why the video could not be opened.
    refusals: (Sender<String>, Receiver<String>),
}

impl Exports {
    /// `wake` is called when an export is over.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            is_in_background: trial::is_in_background(),
            ..Self::with(produce::producer(), wake)
        }
    }

    fn with(
        produce: impl Fn(ProjectConfig) -> Work + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            produce: Box::new(produce),
            wake: Arc::new(wake),
            state: State::Idle,
            wish: None,
            closing: Closing::No,
            button_since: Some(f64::NEG_INFINITY),
            is_in_background: false,
            news: Vec::new(),
            refusals: mpsc::channel(),
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, State::Running(_))
    }

    /// Whether [`strip`](Self::strip) has something to show.
    pub fn has_strip(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    pub fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }

    /// Follows the export and the close button. Also works while the window is hidden, so it does
    /// not use the time of the interface.
    pub fn update(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.refusals.1.try_recv() {
            if let State::Done { problem, .. } = &mut self.state {
                *problem = Some(message);
            }
        }
        if let State::Running(running) = &mut self.state {
            if let Some(outcome) = running.job.outcome() {
                self.button_since = None;
                self.state = match outcome {
                    // Even if it was cancelled in the last moment: the file is there.
                    Ok(video) => State::Done {
                        video,
                        shows_script: false,
                        problem: None,
                    },
                    Err(Failure::Cancelled) => {
                        let done = "Video üretimi iptal edildi; yarım dosya bırakılmadı.";
                        self.news.push(News::Say(done));
                        State::Idle
                    }
                    Err(Failure::Problem(problem)) => State::Failed {
                        problem,
                        shows_detail: false,
                    },
                };
            } else {
                running.observe();
                let is_moving = running.share().is_none();
                ctx.request_repaint_after(if is_moving { REFRESH_MOVING } else { REFRESH });
            }
        }
        self.guard_closing(ctx);
    }

    fn guard_closing(&mut self, ctx: &egui::Context) {
        let (is_requested, is_minimized) = ctx.input(|input| {
            let window = input.viewport();
            (window.close_requested(), window.minimized == Some(true))
        });
        if !self.is_running() {
            if matches!(self.closing, Closing::Waiting(_)) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            self.closing = Closing::No;
            return;
        }
        if !is_requested {
            return;
        }
        match self.closing {
            Closing::Waiting(since) if since.elapsed() > PATIENCE => return,
            Closing::Waiting(_) => {}
            Closing::No | Closing::Asking => self.closing = Closing::Asking,
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if self.is_in_background {
            return;
        }
        // The question has to be seen, and the user is dealing with this window anyway.
        if is_minimized {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// The main button: starts an export, or cancels the one that runs.
    pub fn button(&mut self, ui: &mut egui::Ui, is_valid: bool) {
        let now = ui.input(|input| input.time);
        let rest = *self.button_since.get_or_insert(now) + DOUBLE_CLICK - now;
        let is_ready = rest <= 0.0;
        if !is_ready {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(rest));
        }
        let State::Running(running) = &mut self.state else {
            let reason = if is_valid {
                "Birazdan yeniden basabilirsin."
            } else {
                "Önce soldaki “düzeltilmeli” yazan bölümdeki ayarları düzelt."
            };
            let make = theme::primary_button(ui, is_valid && is_ready, NAME)
                .on_hover_text(
                    "Şu anki ayarlarla ve bu şans numarasıyla sesli bir MP4 üretir; Videolar \
                     içindeki Sekans klasörüne koyar.",
                )
                .on_disabled_hover_text(reason);
            if make.clicked() {
                self.wish = Some(1);
                ui.ctx().request_repaint();
            }
            return;
        };
        let size = egui::vec2(theme::button_width(ui, NAME), 0.0);
        let button = Button::new("İptal").min_size(size);
        let cancel = ui
            .add_enabled(is_ready && !running.is_cancelled, button)
            .on_hover_text("Üretimi durdurur; yarım dosya bırakmaz.");
        if cancel.clicked() {
            running.cancel();
        }
    }

    /// Starts the export if the button was used. Call it last in every frame.
    ///
    /// It waits for one more frame: a number that was still being typed is only taken over by the
    /// settings when its box notices that it lost the keyboard.
    pub fn begin(&mut self, ctx: &egui::Context, session: &Session) {
        match self.wish.take() {
            None => return,
            Some(0) => {}
            Some(frames) => {
                self.wish = Some(frames - 1);
                ctx.request_repaint();
                return;
            }
        }
        if self.is_running() || !session.errors().is_empty() {
            return;
        }
        let config = session.config().clone();
        let wake = self.wake.clone();
        self.button_since = None;
        self.state = match Job::start((self.produce)(config.clone()), move || wake()) {
            Ok(job) => State::Running(Box::new(Running {
                job,
                config,
                began: Instant::now(),
                estimate: Estimate::new(),
                is_cancelled: false,
            })),
            Err(error) => State::Failed {
                problem: Problem {
                    message: "Video üretimi başlatılamadı. Açık programların bazılarını kapatıp \
                              yeniden dene."
                        .to_owned(),
                    detail: Some(error.to_string()),
                    command: None,
                },
                shows_detail: false,
            },
        };
        ctx.request_repaint();
    }

    /// What the export is doing or what became of it.
    pub fn strip(&mut self, ui: &mut egui::Ui, session: &Session) {
        let mut is_read = false;
        match &mut self.state {
            State::Idle => {}
            State::Running(running) => running.show(ui, session),
            State::Done {
                video,
                shows_script,
                problem,
            } => {
                is_read = headline(ui, |ui| {
                    ui.label(theme::section("Video hazır"));
                    let seconds = video.seconds.round() as u64;
                    let length = format!("{}:{:02}", seconds / 60, seconds % 60);
                    ui.label(RichText::new(length).weak())
                        .on_hover_text("Videonun süresi.");
                    if let Some(name) = video.mp4.file_name() {
                        ui.add(Label::new(name.to_string_lossy()).truncate());
                    }
                });
                ui.horizontal(|ui| {
                    let watch = ui
                        .button("Videoyu aç")
                        .on_hover_text("Videoyu bilgisayarındaki oynatıcıda açar.");
                    let find = ui
                        .button("Klasörü göster")
                        .on_hover_text("Videonun bulunduğu klasörü açar.");
                    for (button, target) in [(watch, Target::Video), (find, Target::Folder)] {
                        if button.clicked() {
                            *problem = None;
                            let (sender, wake) = (self.refusals.0.clone(), self.wake.clone());
                            open::open(target, video.mp4.clone(), move |message| {
                                let _ = sender.send(message);
                                wake();
                            });
                            if target == Target::Video {
                                self.news.push(News::Opened);
                            }
                        }
                    }
                    let copy = ui.button("Replikleri kopyala").on_hover_text(
                        "Videodaki yazıları süreleriyle birlikte kopyalar; istediğin yere \
                         yapıştırabilirsin.",
                    );
                    if copy.clicked() {
                        ui.ctx().copy_text(video.script.clone());
                        self.news.push(News::Say("Replikler kopyalandı."));
                    }
                    toggle(ui, shows_script, "Replikleri göster", "Replikleri gizle");
                });
                for note in problem.iter().chain(&video.note) {
                    let color = ui.visuals().warn_fg_color;
                    ui.label(RichText::new(note).color(color).small());
                }
                if *shows_script {
                    long_text(ui, &video.script, TextStyle::Small);
                }
            }
            State::Failed {
                problem,
                shows_detail,
            } => {
                is_read = headline(ui, |ui| {
                    let color = ui.visuals().error_fg_color;
                    ui.label(theme::section("Video üretilemedi").color(color));
                });
                ui.label(&problem.message);
                if problem.command.is_some() || problem.detail.is_some() {
                    ui.horizontal(|ui| {
                        if let Some(command) = problem.command
                            && ui.button("Komutu kopyala").clicked()
                        {
                            ui.ctx().copy_text(command.to_owned());
                            self.news.push(News::Say("Komut kopyalandı."));
                        }
                        if let Some(detail) = &problem.detail {
                            toggle(ui, shows_detail, "Ayrıntıyı göster", "Ayrıntıyı gizle");
                            if *shows_detail && ui.button("Ayrıntıyı kopyala").clicked() {
                                ui.ctx().copy_text(detail.clone());
                                self.news.push(News::Say("Ayrıntı kopyalandı."));
                            }
                        }
                    });
                }
                if let Some(detail) = &problem.detail
                    && *shows_detail
                {
                    long_text(ui, detail, TextStyle::Monospace);
                }
            }
        }
        if is_read {
            self.state = State::Idle;
        }
    }

    /// Asks before the application is closed in the middle of an export.
    pub fn question(&mut self, ctx: &egui::Context) {
        let State::Running(running) = &mut self.state else {
            return;
        };
        if self.closing == Closing::No {
            return;
        }
        let is_waiting = matches!(self.closing, Closing::Waiting(_));
        let modal = egui::Modal::new(egui::Id::unique("close during export"))
            .frame(theme::dialog(ctx))
            .show(ctx, |ui| {
                ui.set_width(QUESTION_WIDTH);
                if is_waiting {
                    ui.label(RichText::new("Üretim iptal ediliyor").heading());
                    ui.label("Bitince Sekans kendiliğinden kapanacak.");
                    return None;
                }
                ui.label(RichText::new("Video hâlâ üretiliyor").heading());
                ui.label("Şimdi kapatırsan bu video kaydedilmez.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let stop = ui.button("Üretimi iptal edip kapat").clicked();
                    let go_on = ui.button("Üretime devam et");
                    // Enter must not throw the video away.
                    if ui.memory(|memory| memory.focused().is_none()) {
                        go_on.request_focus();
                    }
                    if stop {
                        Some(true)
                    } else {
                        go_on.clicked().then_some(false)
                    }
                })
                .inner
            });
        match modal.inner {
            Some(true) => {
                running.cancel();
                self.closing = Closing::Waiting(Instant::now());
            }
            Some(false) => self.closing = Closing::No,
            None if !is_waiting && modal.should_close() => self.closing = Closing::No,
            None => {}
        }
    }
}

impl Running {
    fn cancel(&mut self) {
        self.is_cancelled = true;
        self.job.cancel();
    }

    fn observe(&mut self) {
        if let Some(Progress {
            stage: Stage::Video,
            frame,
            total: Some(total),
        }) = self.job.progress()
        {
            let now = self.began.elapsed().as_secs_f64();
            self.estimate.observe(now, frame, total);
        }
    }

    /// Finished part of the whole. `None` while nobody knows.
    fn share(&self) -> Option<f32> {
        // The end belongs to the finished file, which still has to be completed and verified.
        const LAST: f32 = 0.99;
        if self.is_cancelled {
            return None;
        }
        match self.job.progress()? {
            Progress {
                stage: Stage::Video,
                frame,
                total: Some(total),
            } => Some((frame as f32 / total.max(1) as f32).min(LAST)),
            Progress {
                stage: Stage::Finishing,
                ..
            } => Some(LAST),
            _ => None,
        }
    }

    fn show(&self, ui: &mut egui::Ui, session: &Session) {
        let progress = self.job.progress();
        let share = self.share();
        let stage = match progress {
            _ if self.is_cancelled => "İptal ediliyor".to_owned(),
            None => "Hazırlanıyor".to_owned(),
            Some(progress) => progress.stage.to_string(),
        };
        let numbers = progress.filter(|_| !self.is_cancelled).map(|progress| {
            let rest = match progress.stage {
                Stage::Finishing => "Birkaç saniye kaldı".to_owned(),
                _ => self.estimate.text(),
            };
            let frame = progress.frame;
            match (progress.stage, progress.total) {
                (Stage::Video | Stage::Finishing, Some(total)) => {
                    format!("Kare {frame} / {total}   {rest}")
                }
                _ => rest,
            }
        });
        ui.horizontal(|ui| {
            ui.label(theme::section(stage));
            if let Some(share) = share {
                ui.label(format!("%{}", (share * 100.0) as u32));
            }
            if let Some(numbers) = numbers {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| ui.label(RichText::new(numbers).weak()));
            }
        });
        theme::progress_bar(ui, share, "Video üretimi");
        let note = if self.config == *session.config() {
            "Ayarları değiştirebilirsin; bu videoyu etkilemez."
        } else {
            "Değiştirdiğin ayarlar bu videoya girmez, sonraki videoda geçerli olur."
        };
        ui.label(RichText::new(note).weak().small());
    }
}

/// The first line of a result. Whether the user has read it.
fn headline(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.horizontal(|ui| {
        let close = "Kapat";
        let rest =
            ui.available_width() - theme::button_width(ui, close) - ui.spacing().item_spacing.x;
        ui.allocate_ui(egui::vec2(rest, theme::CONTROL_HEIGHT), |ui| {
            ui.set_width(rest);
            ui.horizontal(|ui| add(ui));
        });
        ui.add(theme::quiet_button(close)).clicked()
    })
    .inner
}

fn toggle(ui: &mut egui::Ui, is_on: &mut bool, show: &str, hide: &str) {
    let name = if *is_on { hide } else { show };
    if ui.add(theme::quiet_button(name)).clicked() {
        *is_on = !*is_on;
    }
}

/// Text that can be selected, and scrolls if it is long.
fn long_text(ui: &mut egui::Ui, text: &str, style: TextStyle) {
    ScrollArea::vertical()
        .max_height(TEXT_HEIGHT)
        // The strip grows for it.
        .min_scrolled_height(TEXT_HEIGHT)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add(Label::new(RichText::new(text.trim_end()).text_style(style)).selectable(true));
        });
}

#[cfg(test)]
pub mod tests {
    use std::{path::PathBuf, sync::Mutex, thread};

    use sekans_export::ExportError;

    use super::*;
    use crate::{
        app::MIN_WINDOW_SIZE,
        screen::Screen,
        settings::{ball_mut, random::Rng, random::shuffled},
    };

    pub enum Step {
        Report(Progress),
        End(job::Outcome),
        Panic,
    }

    /// An export that does what the test says, and otherwise waits to be cancelled.
    pub struct Script {
        steps: Sender<Step>,
        /// Settings of all exports so far.
        pub started: Arc<Mutex<Vec<ProjectConfig>>>,
    }

    impl Script {
        pub fn send(&self, step: Step) {
            self.steps.send(step).unwrap();
        }

        pub fn report(&self, stage: Stage, frame: u64, total: Option<u64>) {
            self.send(Step::Report(Progress {
                stage,
                frame,
                total,
            }));
        }
    }

    pub fn scripted() -> (Exports, Script) {
        let (steps, incoming) = mpsc::channel();
        let incoming = Arc::new(Mutex::new(incoming));
        let started = Arc::new(Mutex::new(Vec::new()));
        let list = started.clone();
        let produce = move |config| {
            list.lock().unwrap().push(config);
            let incoming: Arc<Mutex<Receiver<Step>>> = incoming.clone();
            let work: Work = Box::new(move |cancel, report| {
                while !cancel.is_cancelled() {
                    let step = incoming
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_millis(1));
                    match step {
                        Ok(Step::Report(progress)) => report(progress),
                        Ok(Step::End(outcome)) => return outcome,
                        Ok(Step::Panic) => panic!("scripted panic"),
                        Err(_) => {}
                    }
                }
                Err(Failure::Cancelled)
            });
            work
        };
        (Exports::with(produce, || {}), Script { steps, started })
    }

    pub fn video() -> Video {
        Video {
            mp4: PathBuf::from("C:/Videolar/Sekans/top-katlama_2026-12-22_001.mp4"),
            seconds: 31.0,
            script: "Video süresi: 00:31.0\nKonuşma: Yok\n".to_owned(),
            note: None,
        }
    }

    struct Desk {
        exports: Exports,
        session: Session,
        news: Vec<News>,
    }

    fn desk() -> (Screen<Desk>, Script) {
        let (exports, script) = scripted();
        let desk = Desk {
            exports,
            session: Session::new(ProjectConfig::default()),
            news: Vec::new(),
        };
        let width = MIN_WINDOW_SIZE.x - 4.0 * f32::from(theme::GAP);
        let screen = Screen::with_width(width, desk, |desk, ui| {
            desk.exports.update(ui.ctx());
            desk.news.extend(desk.exports.take_news());
            desk.exports.button(ui, desk.session.errors().is_empty());
            desk.exports.strip(ui, &desk.session);
            desk.exports.question(ui.ctx());
            desk.exports.begin(ui.ctx(), &desk.session);
        });
        (screen, script)
    }

    /// Lets the other thread work until this text is there, or gone.
    fn wait(screen: &mut Screen<Desk>, text: &str, is_there: bool) {
        for _ in 0..2000 {
            if screen.shows(text) == is_there {
                // A dialog needs a moment to find its place.
                screen.frame(vec![]);
                screen.frame(vec![]);
                return;
            }
            thread::sleep(Duration::from_millis(2));
            screen.frame(vec![]);
        }
        panic!("{text}: {is_there}");
    }

    /// Lets the time of a double click pass.
    fn rest(screen: &mut Screen<Desk>, name: &str) {
        for _ in 0..3 {
            screen.frame(vec![]);
        }
        assert!(!screen.is_disabled(name));
    }

    fn start(screen: &mut Screen<Desk>) {
        rest(screen, NAME);
        screen.click(NAME);
        wait(screen, "İptal", true);
        rest(screen, "İptal");
    }

    /// Lets the other thread work until the main button has this name, and not a frame longer.
    fn wait_for_button(screen: &mut Screen<Desk>, name: &str) {
        for _ in 0..2000 {
            if screen.shows(name) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
            screen.frame(vec![]);
        }
        panic!("no {name}");
    }

    #[test]
    fn a_video_from_the_button_to_the_result() {
        let (mut screen, script) = desk();
        start(&mut screen);
        assert!(!screen.shows(NAME), "only one at a time");
        assert!(screen.shows("Hazırlanıyor"));

        script.report(Stage::Simulation, 30, None);
        wait(&mut screen, "Oyun hesaplanıyor", true);
        assert!(screen.shows("Kalan süre hesaplanıyor"));
        assert!(!screen.shows("%0"), "nobody knows yet");

        script.report(Stage::Video, 820, Some(1950));
        wait(&mut screen, "%42", true);
        assert!(screen.shows("Video üretiliyor"));
        assert!(screen.shows("Kare 820 / 1950   Kalan süre hesaplanıyor"));

        // Changed settings are for the next video, and that is said.
        let original = screen.state.session.config().clone();
        assert!(screen.shows("Ayarları değiştirebilirsin; bu videoyu etkilemez."));
        let other = shuffled(&original, &mut Rng::new(3));
        screen.state.session.replace(other);
        let note = "Değiştirdiğin ayarlar bu videoya girmez, sonraki videoda geçerli olur.";
        wait(&mut screen, note, true);
        assert_eq!(*script.started.lock().unwrap(), [original]);

        script.report(Stage::Finishing, 1950, Some(1950));
        wait(&mut screen, "%99", true);
        script.send(Step::End(Ok(video())));
        wait(&mut screen, "Video hazır", true);
        assert_eq!(screen.state.news, []);
        assert!(screen.shows("top-katlama_2026-12-22_001.mp4"));
        assert!(!screen.is_disabled(NAME));
        screen.click("Replikleri göster");
        assert!(screen.shows(video().script.trim_end()));
        screen.click("Replikleri kopyala");
        assert_eq!(screen.copied.as_deref(), Some(video().script.as_str()));
        screen.click("Kapat");
        assert!(!screen.shows("Video hazır"));
    }

    #[test]
    fn cancelling_is_no_error() {
        let (mut screen, script) = desk();
        // The second click of a double click does not cancel.
        let place = screen.bounds(NAME).center();
        screen.click(NAME);
        screen.click_at(place);
        assert!(screen.state.exports.is_running());
        script.report(Stage::Video, 5, Some(100));
        wait(&mut screen, "%5", true);
        screen.click("İptal");
        wait(&mut screen, NAME, true);
        assert!(!screen.shows("Video üretilemedi"));
        assert!(!screen.state.exports.has_strip());
        assert!(matches!(screen.state.news[..], [News::Say(text)] if text.contains("iptal")));
        // And again.
        start(&mut screen);
        assert_eq!(script.started.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_double_click_on_cancel_does_not_start_again() {
        let (mut screen, script) = desk();
        start(&mut screen);
        let place = screen.bounds("İptal").center();
        screen.click("İptal");
        wait_for_button(&mut screen, NAME);
        assert!(screen.is_disabled(NAME));
        screen.click_at(place);
        for _ in 0..3 {
            screen.frame(vec![]);
        }
        assert_eq!(script.started.lock().unwrap().len(), 1);
        assert!(!screen.state.exports.is_running());
        // After that it works as usual.
        screen.click(NAME);
        screen.frame(vec![]);
        assert_eq!(script.started.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_cancelling_click_that_comes_too_late_keeps_the_result() {
        for outcome in [
            Ok(video()),
            Err(ExportError::Crashed("driver".to_owned()).into()),
        ] {
            let title = match outcome {
                Ok(_) => "Video hazır",
                Err(_) => "Video üretilemedi",
            };
            let (mut screen, script) = desk();
            start(&mut screen);
            let place = screen.bounds("İptal").center();
            script.send(Step::End(outcome));
            wait_for_button(&mut screen, NAME);
            screen.click_at(place);
            for _ in 0..3 {
                screen.frame(vec![]);
            }
            assert_eq!(script.started.lock().unwrap().len(), 1);
            assert!(screen.shows(title));
        }
    }

    #[test]
    fn a_trial_never_brings_the_window_to_the_front() {
        for is_in_background in [false, true] {
            let (mut screen, _script) = desk();
            screen.state.exports.is_in_background = is_in_background;
            start(&mut screen);
            screen.close();
            assert!(screen.commands.contains(&ViewportCommand::CancelClose));
            let comes = screen.commands.contains(&ViewportCommand::Focus);
            assert_eq!(comes, !is_in_background);
        }
    }

    #[test]
    fn problems_and_panics_are_shown_with_their_details() {
        let (mut screen, script) = desk();
        start(&mut screen);
        let error = ExportError::Output {
            path: "C:/Videolar".into(),
            source: std::io::ErrorKind::PermissionDenied.into(),
        };
        let message = error.to_string();
        script.send(Step::End(Err(error.into())));
        wait(&mut screen, "Video üretilemedi", true);
        assert!(screen.shows(&message));
        assert!(!screen.shows("permission denied"));
        screen.click("Ayrıntıyı göster");
        assert!(screen.shows("permission denied"));
        screen.click("Ayrıntıyı kopyala");
        assert_eq!(screen.copied.as_deref(), Some("permission denied"));

        // The next export takes the place of the message.
        start(&mut screen);
        assert!(!screen.shows("Video üretilemedi"));
        script.send(Step::Panic);
        wait(&mut screen, "Video üretilemedi", true);
        screen.click("Ayrıntıyı göster");
        assert!(screen.shows("scripted panic"));
    }

    #[test]
    fn settings_with_problems_make_no_video() {
        let (mut screen, script) = desk();
        let mut broken = ProjectConfig::default();
        ball_mut(&mut broken).ball_radius = 18.0;
        // A number that was still in its box when the button was clicked.
        screen.state.exports.wish = Some(1);
        screen.state.session.replace(broken);
        screen.frame(vec![]);
        screen.frame(vec![]);
        assert!(screen.is_disabled(NAME));
        screen.click(NAME);
        assert_eq!(*script.started.lock().unwrap(), []);
    }

    #[test]
    fn closing_asks_first_while_an_export_runs() {
        let question = "Video hâlâ üretiliyor";
        let is_cancelled = |screen: &Screen<Desk>| {
            let commands = &screen.commands;
            commands.contains(&ViewportCommand::CancelClose)
        };
        let (mut screen, script) = desk();
        screen.close();
        assert!(!is_cancelled(&screen), "nothing to lose");

        start(&mut screen);
        for answer in ["Üretime devam et", "Escape"] {
            screen.close();
            assert!(is_cancelled(&screen));
            wait(&mut screen, question, true);
            if answer == "Escape" {
                screen.press(egui::Key::Escape);
            } else {
                screen.click(answer);
            }
            wait(&mut screen, question, false);
            assert!(screen.state.exports.is_running());
        }
        // Enter keeps the video.
        screen.close();
        wait(&mut screen, question, true);
        screen.press(egui::Key::Enter);
        wait(&mut screen, question, false);
        assert!(screen.state.exports.is_running());

        screen.close();
        wait(&mut screen, question, true);
        screen.click("Üretimi iptal edip kapat");
        let is_closed = (0..2000).any(|_| {
            thread::sleep(Duration::from_millis(2));
            screen.frame(vec![]);
            screen.commands.contains(&ViewportCommand::Close)
        });
        assert!(is_closed && !screen.state.exports.is_running());
        screen.close();
        assert!(!is_cancelled(&screen));

        // A video that is ready in the meantime answers the question.
        start(&mut screen);
        screen.close();
        wait(&mut screen, question, true);
        script.send(Step::End(Ok(video())));
        wait(&mut screen, question, false);
        assert!(screen.shows("Video hazır"));
        assert!(!screen.commands.contains(&ViewportCommand::Close));
    }

    #[test]
    fn a_missing_video_is_explained() {
        let (mut screen, script) = desk();
        start(&mut screen);
        script.send(Step::End(Ok(video())));
        wait(&mut screen, "Video hazır", true);
        screen.click("Videoyu aç");
        wait(
            &mut screen,
            "Video yerinde yok; taşınmış veya silinmiş olabilir.",
            true,
        );
        assert_eq!(screen.state.news.last(), Some(&News::Opened));
    }

    #[test]
    fn everything_fits_into_the_smallest_window() {
        let (mut screen, script) = desk();
        let width = MIN_WINDOW_SIZE.x - 4.0 * f32::from(theme::GAP);
        let row = |screen: &Screen<Desk>, names: &[&str]| {
            let places: Vec<_> = names.iter().map(|name| screen.bounds(name)).collect();
            for pair in places.windows(2) {
                assert!(pair[0].right() < pair[1].left(), "{names:?} {pair:?}");
            }
            assert!(places.last().unwrap().right() <= width + 0.5, "{places:?}");
        };
        start(&mut screen);
        script.report(Stage::Video, 10_820, Some(11_950));
        let numbers = "Kare 10820 / 11950   Kalan süre hesaplanıyor";
        wait(&mut screen, numbers, true);
        row(&screen, &["Video üretiliyor", "%90", numbers]);
        script.send(Step::End(Ok(video())));
        wait(&mut screen, "Video hazır", true);
        row(
            &screen,
            &[
                "Video hazır",
                "0:31",
                "top-katlama_2026-12-22_001.mp4",
                "Kapat",
            ],
        );
        let buttons = [
            "Videoyu aç",
            "Klasörü göster",
            "Replikleri kopyala",
            "Replikleri göster",
        ];
        row(&screen, &buttons);
    }
}
