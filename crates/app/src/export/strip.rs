//! What the export is doing or what became of it, above the screen that is open.

use eframe::egui::{self, Button, Label, RichText, ScrollArea, TextStyle};
use sekans_export::Stage;

use super::{
    Exports, News, Running, State, Subject,
    estimate::total_text,
    job::Problem,
    open::{self, Target},
    panel::Panel,
    queue::Fate,
};
use crate::theme;

/// Highest part of the strip for the script or the details, in points.
const TEXT_HEIGHT: f32 = 96.0;
/// The same where there is little room, also for the whole message of a problem.
const LOW_TEXT_HEIGHT: f32 = 48.0;
const BAR_NAME: &str = "Video üretimi";
const CLOSE: &str = "Kapat";
const RESUME: &str = "Sürdür";
pub const RESUME_HELP: &str = "Sıradaki videoları üretmeye devam eder.";
const LIST_HELP: &str = "Sıradaki videoları gösterir; sırayı değiştirebilir, silebilir veya \
                         duraklatabilirsin.";

/// Why there is no video, and how much of it is shown.
pub struct Trouble {
    pub problem: Problem,
    shows_detail: bool,
    /// Whether the whole message is shown where there is little room.
    is_open: bool,
}

/// What the strip says about the list while one of its videos is made.
struct Line {
    /// "3 / 10"
    count: String,
    text: String,
    note: String,
}

impl Exports {
    /// Draws nothing if there is nothing to say. `now` is what the open screen shows. A low strip
    /// has everything in one row until the user wants to see more.
    pub fn strip(&mut self, ui: &mut egui::Ui, now: Subject, is_low: bool) {
        let text_height = if is_low { LOW_TEXT_HEIGHT } else { TEXT_HEIGHT };
        let mut is_read = false;
        let line = self.line(now);
        match &mut self.state {
            State::Idle if !self.queue.is_empty() => self.queue_strip(ui, is_low),
            State::Idle => {}
            State::Running(running) => {
                if running.show(ui, now, is_low, line.as_ref()) {
                    self.open_panel(ui.ctx());
                }
            }
            State::Done {
                video,
                shows_script,
                problem,
            } => {
                let mut open_buttons = |ui: &mut egui::Ui| {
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
                };
                let mut script_buttons = |ui: &mut egui::Ui, news: &mut Vec<News>| {
                    let copy = ui.button("Replikleri kopyala").on_hover_text(
                        "Videodaki yazıları süreleriyle birlikte kopyalar; istediğin yere \
                         yapıştırabilirsin.",
                    );
                    if copy.clicked() {
                        ui.ctx().copy_text(video.script.clone());
                        news.push(News::Say("Replikler kopyalandı.".to_owned()));
                    }
                    toggle(ui, shows_script, "Replikleri göster", "Replikleri gizle");
                };
                let mut news = Vec::new();
                is_read = headline(ui, CLOSE, theme::quiet_button(CLOSE), |ui| {
                    ui.label(theme::section("Video hazır"));
                    let seconds = video.seconds.round() as u64;
                    let length = format!("{}:{:02}", seconds / 60, seconds % 60);
                    ui.label(RichText::new(length).weak())
                        .on_hover_text("Videonun süresi.");
                    if is_low {
                        open_buttons(ui);
                        ui.menu_button("Replikler", |ui| script_buttons(ui, &mut news))
                            .response
                            .on_hover_text("Videodaki yazılar, süreleriyle birlikte.");
                    }
                    if let Some(name) = video.mp4.file_name() {
                        ui.add(Label::new(name.to_string_lossy()).truncate());
                    }
                });
                if !is_low {
                    ui.horizontal(|ui| {
                        open_buttons(ui);
                        script_buttons(ui, &mut news);
                    });
                }
                self.news.append(&mut news);
                for note in problem.iter().chain(&video.note) {
                    let color = ui.visuals().warn_fg_color;
                    ui.label(RichText::new(note).color(color).small());
                }
                if *shows_script {
                    long_text(ui, &video.script, TextStyle::Small, text_height);
                }
            }
            State::Failed(trouble) => {
                let color = ui.visuals().error_fg_color;
                let title = theme::section("Video üretilemedi").color(color);
                let close = (CLOSE, theme::quiet_button(CLOSE));
                is_read = trouble.show(ui, title, close, is_low, &mut self.news, |_| {});
            }
        }
        if is_read {
            self.state = State::Idle;
        }
    }
}

impl Exports {
    /// `None` without a list.
    fn line(&self, now: Subject) -> Option<Line> {
        let State::Running(running) = &self.state else {
            return None;
        };
        running.entry?;
        let count = self.queue.count();
        let name = running.content.name();
        let next = match count.waiting {
            0 => "Sıradaki son video".to_owned(),
            _ if self.queue.is_paused() => {
                "Duraklatıldı: bu video bitecek, sıradaki başlamayacak".to_owned()
            }
            _ => total_text(self.rest()),
        };
        let free = match now {
            Subject::Game(_) => "ayarları değiştirebilirsin",
            Subject::Project(_) => "düzenlemeye devam edebilirsin",
        };
        Some(Line {
            count: format!("Sıra: {} / {}", count.done, count.all),
            text: format!("{name}. {next}."),
            note: format!(
                "Sıradaki videolar eklendikleri andaki hâliyle üretilir; {free}, onları etkilemez."
            ),
        })
    }

    /// While no video of the list is made: it is paused, or everything is over.
    fn queue_strip(&mut self, ui: &mut egui::Ui, is_low: bool) {
        let count = self.queue.count();
        let mut opens = false;
        if !count.is_over() {
            let title = theme::section("Sıra duraklatıldı").color(ui.visuals().warn_fg_color);
            let mut list_button = |ui: &mut egui::Ui| {
                let name = format!("Sıra: {} / {}", count.done, count.all);
                opens = ui.button(name).on_hover_text(LIST_HELP).clicked();
            };
            let resume = (RESUME, Button::new(RESUME));
            let resumes = match &mut self.queue.trouble {
                Some(trouble) => {
                    trouble.show(ui, title, resume, is_low, &mut self.news, list_button)
                }
                None => headline(ui, resume.0, resume.1, |ui| {
                    ui.label(title);
                    list_button(ui);
                    let text = format!(
                        "Bekleyen {} video, “{RESUME}”e basınca üretilir.",
                        count.waiting
                    );
                    ui.add(Label::new(text).truncate());
                }),
            };
            if resumes && !self.is_echo(ui.ctx()) {
                self.queue.resume();
                self.touch(ui.ctx());
                ui.ctx().request_repaint();
            }
        } else {
            // The last one leads to the folder of all of them.
            let videos = self.queue.entries().iter().rev();
            let mut videos = videos.filter_map(|entry| match &entry.fate {
                Fate::Done(video) => Some(video.mp4.clone()),
                _ => None,
            });
            let last = videos.next();
            let mut shows_folder = false;
            let is_read = headline(ui, CLOSE, theme::quiet_button(CLOSE), |ui| {
                ui.label(theme::section(count.summary()));
                if last.is_some() {
                    shows_folder = ui
                        .button("Klasörü göster")
                        .on_hover_text("Videoların bulunduğu klasörü açar.")
                        .clicked();
                }
                opens = ui
                    .button("Listeyi göster")
                    .on_hover_text("Videoları tek tek gösterir; üretilemeyenlerin nedeni de orada.")
                    .clicked();
            });
            if let Some(video) = last.filter(|_| shows_folder) {
                self.open(Target::Folder, video);
            }
            if let Some(problem) = &self.open_problem {
                let color = ui.visuals().warn_fg_color;
                ui.label(RichText::new(problem).color(color).small());
            }
            if is_read && !self.is_echo(ui.ctx()) {
                self.queue.clear();
                self.open_problem = None;
            }
        }
        if opens {
            self.open_panel(ui.ctx());
        }
    }

    fn open_panel(&mut self, ctx: &egui::Context) {
        if !self.is_echo(ctx) {
            self.panel = Some(Panel::default());
            self.open_problem = None;
        }
    }

    /// Opens a video of the list, or its folder.
    pub(super) fn open(&mut self, target: Target, video: std::path::PathBuf) {
        self.open_problem = None;
        let (sender, wake) = (self.refusals.0.clone(), self.wake.clone());
        open::open(target, video, move |message| {
            let _ = sender.send(message);
            wake();
        });
        if target == Target::Video {
            self.news.push(News::Opened);
        }
    }
}

impl Trouble {
    pub fn new(problem: Problem) -> Self {
        Self {
            problem,
            shows_detail: false,
            is_open: false,
        }
    }

    /// `close` is the name and the button at the end of the first line. Returns whether it was
    /// used. `more` adds something after the title.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        title: RichText,
        close: (&str, Button),
        is_low: bool,
        news: &mut Vec<News>,
        more: impl FnOnce(&mut egui::Ui),
    ) -> bool {
        let Self {
            problem,
            shows_detail,
            is_open,
        } = self;
        let text_height = if is_low { LOW_TEXT_HEIGHT } else { TEXT_HEIGHT };
        let is_short = is_low && !*is_open;
        let is_closed = headline(ui, close.0, close.1, |ui| {
            ui.label(title);
            more(ui);
            let (show, hide) = ("Tamamını göster", "Kısalt");
            if is_short {
                before(ui, show, |ui| {
                    ui.add(Label::new(&problem.message).truncate());
                });
            }
            if is_low {
                toggle(ui, is_open, show, hide);
            }
        });
        if is_short {
            return is_closed;
        }
        let mut all = |ui: &mut egui::Ui| {
            ui.label(&problem.message);
            if problem.command.is_some() || problem.detail.is_some() {
                ui.horizontal(|ui| {
                    copy_command(ui, problem, news);
                    if let Some(detail) = &problem.detail {
                        toggle(ui, shows_detail, "Ayrıntıyı göster", "Ayrıntıyı gizle");
                        if *shows_detail && ui.button("Ayrıntıyı kopyala").clicked() {
                            ui.ctx().copy_text(detail.clone());
                            news.push(News::Say("Ayrıntı kopyalandı.".to_owned()));
                        }
                    }
                });
            }
            if let Some(detail) = &problem.detail
                && *shows_detail
            {
                long_text(ui, detail, TextStyle::Monospace, text_height);
            }
        };
        if is_low {
            scrolling(text_height).show(ui, all);
        } else {
            all(ui);
        }
        is_closed
    }
}

/// Only for problems that a command solves.
pub fn copy_command(ui: &mut egui::Ui, problem: &Problem, news: &mut Vec<News>) {
    if let Some(command) = problem.command
        && ui.button("Komutu kopyala").clicked()
    {
        ui.ctx().copy_text(command.to_owned());
        news.push(News::Say("Komut kopyalandı.".to_owned()));
    }
}

impl Running {
    /// Returns whether the list is to be opened.
    fn show(&self, ui: &mut egui::Ui, now: Subject, is_low: bool, line: Option<&Line>) -> bool {
        let list_button = |ui: &mut egui::Ui, line: &Line| {
            ui.button(&line.count).on_hover_text(LIST_HELP).clicked()
        };
        let mut opens = false;
        let progress = self.job.progress();
        let share = self.share();
        let stage = match progress {
            _ if self.is_cancelled => "İptal ediliyor".to_owned(),
            None => "Hazırlanıyor".to_owned(),
            Some(progress) => progress.stage.to_string(),
        };
        let progress = progress.filter(|_| !self.is_cancelled);
        let rest = progress.map(|progress| match progress.stage {
            Stage::Finishing => "Birkaç saniye kaldı".to_owned(),
            _ => self.estimate.text(),
        });
        let frames = progress.and_then(|progress| match (progress.stage, progress.total) {
            (Stage::Video | Stage::Finishing, Some(total)) => {
                Some(format!("Kare {} / {total}", progress.frame))
            }
            _ => None,
        });
        let note = line.map_or_else(|| self.content.note(now), |line| line.note.as_str());
        let title = |ui: &mut egui::Ui| {
            ui.label(theme::section(stage));
            if let Some(share) = share {
                ui.label(format!("%{}", (share * 100.0) as u32));
            }
        };
        let right = egui::Layout::right_to_left(egui::Align::Center);
        if is_low {
            let line_text = line.map(|line| line.text.clone());
            let parts = [line_text, frames, Some(note.to_owned())];
            let more = parts.into_iter().flatten().collect::<Vec<_>>().join("\n");
            ui.horizontal(|ui| {
                title(ui);
                ui.with_layout(right, |ui| {
                    opens = line.is_some_and(|line| list_button(ui, line));
                    if let Some(rest) = rest {
                        ui.label(RichText::new(rest).weak()).on_hover_text(&more);
                    }
                    theme::progress_bar(ui, share, BAR_NAME).on_hover_text(&more);
                });
            });
            return opens;
        }
        ui.horizontal(|ui| {
            title(ui);
            let numbers = match (frames, rest) {
                (Some(frames), Some(rest)) => Some(format!("{frames}   {rest}")),
                (_, rest) => rest,
            };
            if let Some(numbers) = numbers {
                ui.with_layout(right, |ui| ui.label(RichText::new(numbers).weak()));
            }
        });
        theme::progress_bar(ui, share, BAR_NAME);
        let Some(line) = line else {
            ui.label(RichText::new(note).weak().small());
            return false;
        };
        ui.horizontal(|ui| {
            ui.with_layout(right, |ui| {
                opens = list_button(ui, line);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = RichText::new(&line.text).weak().small();
                    ui.add(Label::new(text).truncate()).on_hover_text(note);
                });
            });
        });
        opens
    }
}

/// The first line of a result, with a button of this name at the end. Whether that was used.
fn headline(
    ui: &mut egui::Ui,
    name: &str,
    button: Button,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    ui.horizontal(|ui| {
        before(ui, name, add);
        ui.add(button).clicked()
    })
    .inner
}

/// Fills a row up to where the last button with this name goes.
fn before(ui: &mut egui::Ui, button: &str, add: impl FnOnce(&mut egui::Ui)) {
    let rest = ui.available_width() - theme::button_width(ui, button) - ui.spacing().item_spacing.x;
    ui.allocate_ui(egui::vec2(rest, theme::CONTROL_HEIGHT), |ui| {
        ui.set_width(rest);
        ui.horizontal(add);
    });
}

fn toggle(ui: &mut egui::Ui, is_on: &mut bool, show: &str, hide: &str) {
    let name = if *is_on { hide } else { show };
    if ui.add(theme::quiet_button(name)).clicked() {
        *is_on = !*is_on;
    }
}

fn scrolling(height: f32) -> ScrollArea {
    ScrollArea::vertical()
        .max_height(height)
        // The strip grows for it.
        .min_scrolled_height(height)
        .auto_shrink([false, true])
}

/// Text that can be selected, and scrolls if it is long.
fn long_text(ui: &mut egui::Ui, text: &str, style: TextStyle, height: f32) {
    scrolling(height).id_salt("long text").show(ui, |ui| {
        ui.add(Label::new(RichText::new(text.trim_end()).text_style(style)).selectable(true));
    });
}
