//! What the export is doing or what became of it, above the screen that is open.

use eframe::egui::{self, Label, RichText, ScrollArea, TextStyle};
use sekans_export::Stage;

use super::{
    Exports, News, Running, State, Subject,
    open::{self, Target},
};
use crate::theme;

/// Highest part of the strip for the script or the details, in points.
const TEXT_HEIGHT: f32 = 96.0;
/// The same where there is little room, also for the whole message of a problem.
const LOW_TEXT_HEIGHT: f32 = 48.0;
const BAR_NAME: &str = "Video üretimi";

impl Exports {
    /// Draws nothing if there is nothing to say. `now` is what the open screen shows. A low strip
    /// has everything in one row until the user wants to see more.
    pub fn strip(&mut self, ui: &mut egui::Ui, now: Subject, is_low: bool) {
        let text_height = if is_low { LOW_TEXT_HEIGHT } else { TEXT_HEIGHT };
        let mut is_read = false;
        match &mut self.state {
            State::Idle => {}
            State::Running(running) => running.show(ui, now, is_low),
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
                        news.push(News::Say("Replikler kopyalandı."));
                    }
                    toggle(ui, shows_script, "Replikleri göster", "Replikleri gizle");
                };
                let mut news = Vec::new();
                is_read = headline(ui, |ui| {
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
            State::Failed {
                problem,
                shows_detail,
                is_open,
            } => {
                let is_short = is_low && !*is_open;
                is_read = headline(ui, |ui| {
                    let color = ui.visuals().error_fg_color;
                    ui.label(theme::section("Video üretilemedi").color(color));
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
                if !is_short {
                    let mut all = |ui: &mut egui::Ui| {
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
                                    if *shows_detail && ui.button("Ayrıntıyı kopyala").clicked()
                                    {
                                        ui.ctx().copy_text(detail.clone());
                                        self.news.push(News::Say("Ayrıntı kopyalandı."));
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
                }
            }
        }
        if is_read {
            self.state = State::Idle;
        }
    }
}

impl Running {
    fn show(&self, ui: &mut egui::Ui, now: Subject, is_low: bool) {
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
        let note = self.content.note(now);
        let title = |ui: &mut egui::Ui| {
            ui.label(theme::section(stage));
            if let Some(share) = share {
                ui.label(format!("%{}", (share * 100.0) as u32));
            }
        };
        let right = egui::Layout::right_to_left(egui::Align::Center);
        if is_low {
            let more = frames.map_or_else(|| note.to_owned(), |frames| format!("{frames}\n{note}"));
            ui.horizontal(|ui| {
                title(ui);
                ui.with_layout(right, |ui| {
                    if let Some(rest) = rest {
                        ui.label(RichText::new(rest).weak()).on_hover_text(&more);
                    }
                    theme::progress_bar(ui, share, BAR_NAME).on_hover_text(&more);
                });
            });
            return;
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
        ui.label(RichText::new(note).weak().small());
    }
}

/// The first line of a result. Whether the user has read it.
fn headline(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.horizontal(|ui| {
        let close = "Kapat";
        before(ui, close, add);
        ui.add(theme::quiet_button(close)).clicked()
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
