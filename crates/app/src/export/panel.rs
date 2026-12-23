//! The list of videos that are made one after the other, in a dialog.

use std::path::PathBuf;

use eframe::egui::{self, Align, Button, Label, Layout, RichText};

use super::{
    Closing, Exports, State,
    content::Content,
    estimate::total_text,
    open::Target,
    queue::{Entry, Fate},
    strip::{RESUME_HELP, copy_command},
};
use crate::theme;

/// Fits into the smallest window.
const WIDTH: f32 = 600.0;
/// Highest list, and what the rest of the dialog needs in a low window.
const LIST_HEIGHT: f32 = 320.0;
const REST_HEIGHT: f32 = 216.0;
/// Column that tells what became of a video.
const FATE_WIDTH: f32 = 104.0;
/// Keeps the buttons in the list away from its scroll bar.
const BAR_MARGIN: i8 = 12;

/// The open dialog.
#[derive(Default)]
pub struct Panel {
    /// Asks before everything that waits is removed.
    asks: bool,
    /// Whether the video that is being made was brought into view.
    is_placed: bool,
    /// The same for the reason why the list stopped.
    is_explained: bool,
}

/// What a button of the list does.
enum Action {
    Pause,
    Resume,
    Shift { id: u64, is_up: bool },
    Remove(u64),
    Retry(u64),
    Watch(PathBuf),
    AskToRemoveWaiting,
    RemoveWaiting,
    KeepWaiting,
    RemoveDone,
}

/// Where a video is among those that wait.
#[derive(Clone, Copy)]
struct Place {
    is_first: bool,
    is_last: bool,
}

impl Exports {
    /// Shows the list if it is open. The question before closing has the window to itself.
    pub fn panel(&mut self, ctx: &egui::Context) {
        if self.queue.is_empty() {
            self.panel = None;
        }
        if self.closing != Closing::No {
            return;
        }
        let Some(panel) = &self.panel else {
            return;
        };
        let count = self.queue.count();
        let asks = panel.asks && count.waiting > 0;
        let (is_placed, is_explained) = (panel.is_placed, panel.is_explained);
        let share = match &self.state {
            State::Running(running) => running.share(),
            _ => None,
        };
        let height = (ctx.content_rect().height() - REST_HEIGHT).clamp(theme::FADE, LIST_HEIGHT);
        let mut action = None;
        let mut news = Vec::new();
        let modal = egui::Modal::new(egui::Id::unique("queue of videos"))
            .frame(theme::dialog(ctx))
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                let right = Layout::right_to_left(Align::Center);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sıra").heading());
                    ui.with_layout(right, |ui| {
                        if count.waiting == 0 {
                            return;
                        }
                        let (name, help, what) = if self.queue.is_paused() {
                            ("Sürdür", RESUME_HELP, Action::Resume)
                        } else {
                            let help = "Üretilen video biter, sıradaki başlamaz.";
                            ("Duraklat", help, Action::Pause)
                        };
                        if ui.button(name).on_hover_text(help).clicked() {
                            action = Some(what);
                        }
                    });
                });
                let mut text = format!("{} / {} video hazır", count.done, count.all);
                if count.failed > 0 {
                    text += &format!(", {} üretilemedi", count.failed);
                }
                if count.waiting > 0 && !self.queue.is_paused() {
                    text += &format!(". {}", total_text(self.rest()));
                }
                ui.label(RichText::new(text + ".").weak());
                if self.queue.is_paused() {
                    let text = if self.is_running() {
                        "Duraklatıldı: üretilen video bitecek, sıradaki başlamayacak."
                    } else {
                        "Duraklatıldı: “Sürdür”e basınca bekleyenler üretilir."
                    };
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .min_scrolled_height(height)
                    .max_height(height)
                    .show(ui, |ui| {
                        let mut margin = egui::Margin::ZERO;
                        margin.right = BAR_MARGIN;
                        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                            if let Some(trouble) = &self.queue.trouble {
                                let reason = ui.label(&trouble.problem.message);
                                if !is_explained {
                                    reason.scroll_to_me(Some(Align::Min));
                                }
                                copy_command(ui, &trouble.problem, &mut news);
                                ui.add_space(6.0);
                            }
                            if let Some(problem) = &self.open_problem {
                                ui.colored_label(ui.visuals().warn_fg_color, problem);
                            }
                            let entries = self.queue.entries();
                            let first = entries.len() - count.waiting;
                            for (index, entry) in entries.iter().enumerate() {
                                let place = Place {
                                    is_first: index == first,
                                    is_last: index + 1 == entries.len(),
                                };
                                let row = ui
                                    .push_id(entry.id, |ui| row(ui, entry, place, share))
                                    .inner;
                                action = row.0.or(action.take());
                                if entry.fate == Fate::Running && !is_placed {
                                    ui.scroll_to_rect(row.1, Some(Align::Center));
                                }
                            }
                        });
                    });
                ui.separator();
                if asks {
                    ui.horizontal(|ui| {
                        let what = match count.waiting {
                            1 => "Bekleyen video".to_owned(),
                            number => format!("Bekleyen {number} video"),
                        };
                        ui.label(format!("{what} sıradan silinsin mi? Bu geri alınamaz."));
                        if ui.button("Evet, sil").clicked() {
                            action = Some(Action::RemoveWaiting);
                        }
                        if ui.button("Hayır").clicked() {
                            action = Some(Action::KeepWaiting);
                        }
                    });
                    return false;
                }
                ui.horizontal(|ui| {
                    let is_closed = ui.button("Kapat").clicked();
                    ui.with_layout(right, |ui| {
                        let waiting = ui
                            .add_enabled(count.waiting > 0, Button::new("Bekleyenleri sil"))
                            .on_hover_text(
                                "Henüz başlamamış videoları sıradan çıkarır. Silmeden önce sorar.",
                            )
                            .on_disabled_hover_text("Bekleyen video yok.");
                        if waiting.clicked() {
                            action = Some(Action::AskToRemoveWaiting);
                        }
                        let done = ui
                            .add_enabled(count.done > 0, Button::new("Bitenleri temizle"))
                            .on_hover_text(
                                "Hazır videoları listeden çıkarır; dosyaları klasörde kalır.",
                            )
                            .on_disabled_hover_text("Biten video yok.");
                        if done.clicked() {
                            action = Some(Action::RemoveDone);
                        }
                    });
                    is_closed
                })
                .inner
            });
        self.news.append(&mut news);
        if modal.inner || modal.should_close() {
            self.panel = None;
        } else {
            self.panel = Some(Panel {
                asks,
                is_placed: true,
                is_explained: self.queue.trouble.is_some(),
            });
        }
        if let Some(action) = action
            && !self.is_echo(ctx)
        {
            self.touch(ctx);
            self.act(action);
            ctx.request_repaint();
        }
    }

    fn act(&mut self, action: Action) {
        let mut asks = false;
        match action {
            Action::Pause => self.queue.pause(),
            Action::Resume => self.queue.resume(),
            Action::Shift { id, is_up } => self.queue.shift(id, is_up),
            Action::Remove(id) => self.queue.remove(id),
            Action::Retry(id) => self.queue.retry(id),
            Action::Watch(video) => self.open(Target::Video, video),
            Action::AskToRemoveWaiting => asks = true,
            Action::RemoveWaiting => self.queue.remove_waiting(),
            Action::KeepWaiting => {}
            Action::RemoveDone => self.queue.remove_done(),
        }
        if let Some(panel) = &mut self.panel {
            panel.asks = asks;
        }
    }
}

/// One video: what became of it, its name, and what can be done. Also returns where it is.
fn row(
    ui: &mut egui::Ui,
    entry: &Entry,
    place: Place,
    share: Option<f32>,
) -> (Option<Action>, egui::Rect) {
    let id = entry.id;
    let mut action = None;
    let error = ui.visuals().error_fg_color;
    let line = ui.horizontal(|ui| {
        let weak = |text: &str| RichText::new(text).weak();
        let fate = match &entry.fate {
            Fate::Waiting => weak("Bekliyor"),
            Fate::Running => RichText::new(match share {
                Some(share) => format!("Üretiliyor %{}", (share * 100.0) as u32),
                None => "Üretiliyor".to_owned(),
            }),
            Fate::Done(_) => RichText::new("Hazır"),
            Fate::Failed(_) => RichText::new("Üretilemedi").color(error),
            Fate::Cancelled => weak("İptal edildi"),
        };
        ui.allocate_ui(egui::vec2(FATE_WIDTH, theme::CONTROL_HEIGHT), |ui| {
            ui.set_width(FATE_WIDTH);
            ui.horizontal(|ui| ui.label(fate));
        });
        // From the right, so that a long name gets what is left.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match &entry.fate {
                Fate::Running => {}
                Fate::Waiting => {
                    let delete = ui
                        .button("Sil")
                        .on_hover_text("Bu videoyu sıradan çıkarır.");
                    if delete.clicked() {
                        action = Some(Action::Remove(id));
                    }
                    for (is_possible, name, is_up, end) in [
                        (!place.is_last, "Aşağı", false, "Zaten en sonda."),
                        (!place.is_first, "Yukarı", true, "Zaten sıradaki ilk video."),
                    ] {
                        let shift = ui
                            .add_enabled(is_possible, Button::new(name))
                            .on_disabled_hover_text(end);
                        if shift.clicked() {
                            action = Some(Action::Shift { id, is_up });
                        }
                    }
                }
                Fate::Done(video) => {
                    let watch = ui
                        .button("Videoyu aç")
                        .on_hover_text("Videoyu bilgisayarındaki oynatıcıda açar.");
                    if watch.clicked() {
                        action = Some(Action::Watch(video.mp4.clone()));
                    }
                }
                Fate::Failed(_) | Fate::Cancelled => {
                    let delete = ui.button("Sil").on_hover_text("Listeden çıkarır.");
                    if delete.clicked() {
                        action = Some(Action::Remove(id));
                    }
                    let retry = ui
                        .button("Yeniden dene")
                        .on_hover_text("Aynı videoyu sıranın başına koyar.");
                    if retry.clicked() {
                        action = Some(Action::Retry(id));
                    }
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(entry.content.name()).truncate())
            });
        });
    });
    if let Fate::Failed(problem) = &entry.fate {
        ui.label(RichText::new(&problem.message).color(error).small());
        if matches!(entry.content, Content::Project(_)) {
            // The copy in the list does not follow the project.
            let hint = "“Düzenle”de bir şey düzelttiysen projeyi yeniden sıraya ekle; buradaki \
                        kopya eski hâliyle kalır.";
            ui.label(RichText::new(hint).weak().small());
        }
        ui.add_space(4.0);
    }
    (action, line.response.rect)
}
