//! Keeps the open project on disk, and the dialog with all projects.

use std::{
    ffi::OsString,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use eframe::egui::{self, Button, Color32, RichText};
use sekans_project::Project;

use super::{
    desk::Desk,
    shelf::{Answer, Entry, Keeper, Request},
    time,
};
use crate::{settings::store::explain, theme};

/// Changes are written once nothing changed for this long.
const PAUSE: Duration = Duration::from_millis(500);
/// Fits into the smallest window.
const WIDTH: f32 = 520.0;
const LIST_HEIGHT: f32 = 236.0;
/// Name and details below each other.
const ROW_HEIGHT: f32 = 38.0;
/// Keeps the buttons in the list away from its scroll bar.
const BAR_MARGIN: i8 = 12;
const LOST: &str = "Uygulama kapanınca değişiklikler kaybolur.";

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// There is no folder for projects.
    Off,
    /// Nothing was changed yet.
    Idle,
    Saving,
    Saved,
    /// Reason in Turkish.
    Failed(String),
}

pub struct Projects {
    /// Taken when the editor is opened for the first time.
    folder: Option<PathBuf>,
    keeper: Option<Keeper>,
    state: State,
    /// Revision of the desk that was saved last, and the number of that request.
    revision: u64,
    number: u64,
    /// The project may be replaced soon; what is changed now would be lost.
    is_waiting: bool,
    /// Name of the file, once there is one.
    saved_name: Option<String>,
    /// Stays until the user has read it.
    pub notice: Option<String>,
    /// `None` until the disk has answered.
    all: Option<Vec<Entry>>,
    /// Why the list may not be complete.
    list_problem: Option<String>,
    dialog: Option<Dialog>,
}

#[derive(Default)]
struct Dialog {
    /// Waits for a yes.
    doomed: Option<OsString>,
    problem: Option<String>,
    /// Closes as soon as the other project is there.
    is_leaving: bool,
}

impl Projects {
    /// Does nothing before the first [`update`](Self::update).
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            state: if folder.is_some() {
                State::Idle
            } else {
                State::Off
            },
            folder,
            keeper: None,
            revision: 0,
            number: 0,
            is_waiting: false,
            saved_name: None,
            notice: None,
            all: None,
            list_problem: None,
            dialog: None,
        }
    }

    /// Whether the project must not be changed right now.
    pub fn is_waiting(&self) -> bool {
        self.is_waiting
    }

    /// As if another project was being opened.
    #[cfg(test)]
    pub fn pretend_to_wait(&mut self) {
        self.is_waiting = true;
    }

    /// Name of the file of the open project, once it has one.
    pub fn saved_name(&self) -> Option<&str> {
        self.saved_name.as_deref()
    }

    /// Call it once in every frame. Returns the project that takes the place of the open one.
    pub fn update(&mut self, ctx: &egui::Context) -> Option<Project> {
        if let Some(folder) = self.folder.take() {
            let ctx = ctx.clone();
            match Keeper::start(folder, PAUSE, move || ctx.request_repaint()) {
                Ok(keeper) => {
                    self.keeper = Some(keeper);
                    self.ask(Request::OpenLast);
                }
                Err(error) => self.state = State::Failed(explain(&error)),
            }
        }
        let mut project = None;
        loop {
            match self.keeper.as_ref().map(Keeper::answer) {
                None | Some(Ok(None)) => break,
                Some(Ok(Some(answer))) => self.take(answer, &mut project),
                Some(Err(())) => {
                    self.keeper = None;
                    self.is_waiting = false;
                    self.state = State::Failed("beklenmeyen bir hata oldu".to_owned());
                }
            }
        }
        project
    }

    fn take(&mut self, answer: Answer, replacement: &mut Option<Project>) {
        match answer {
            Answer::Saved {
                number,
                name,
                has_split,
            } => {
                if number == self.number {
                    self.state = name.as_ref().map_or(State::Idle, |_| State::Saved);
                }
                if has_split && let Some(name) = &name {
                    self.notice = Some(format!(
                        "Bu projenin dosyası başka bir yerde de değişti; aynı proje ikinci bir \
                         Sekans penceresinde açık olabilir. İkisi de kaybolmasın diye buradaki \
                         hâli “{name}” adıyla ayrıca kaydedildi."
                    ));
                }
                self.saved_name = name;
            }
            Answer::NotSaved { number, reason } => {
                if number == self.number {
                    self.state = State::Failed(reason);
                }
            }
            Answer::Listed(all, problem) => {
                self.all = Some(all);
                self.list_problem = problem;
            }
            Answer::Opened(project) => {
                self.start_over(None);
                self.state = State::Saved;
                self.saved_name = Some(project.name.clone());
                *replacement = Some(*project);
            }
            Answer::Blank(notice) => {
                self.start_over(notice);
                *replacement = Some(Project::new(""));
            }
            Answer::Done => {
                self.is_waiting = false;
                if let Some(dialog) = &mut self.dialog {
                    dialog.problem = None;
                }
            }
            Answer::Failed(reason) => {
                self.is_waiting = false;
                if let Some(dialog) = &mut self.dialog {
                    dialog.problem = Some(reason);
                    dialog.is_leaving = false;
                }
            }
        }
    }

    /// Another project comes, whose desk counts from the start.
    fn start_over(&mut self, notice: Option<String>) {
        self.is_waiting = false;
        self.state = State::Idle;
        self.revision = 0;
        self.saved_name = None;
        self.notice = notice;
        if self.dialog.as_ref().is_some_and(|dialog| dialog.is_leaving) {
            self.dialog = None;
        }
    }

    fn ask(&mut self, request: Request) {
        if let Some(keeper) = &self.keeper {
            self.is_waiting |= !matches!(request, Request::Save(..) | Request::List);
            keeper.ask(request);
        }
    }

    /// Saves the project if it was changed. Returns at once.
    pub fn save(&mut self, desk: &Desk) {
        if self.keeper.is_none() || self.is_waiting || self.revision == desk.revision() {
            return;
        }
        self.revision = desk.revision();
        self.number += 1;
        self.state = State::Saving;
        let project = Box::new(desk.project().clone());
        self.ask(Request::Save(self.number, project));
    }

    /// Writes what is left and waits for it.
    pub fn finish(&mut self, desk: &Desk) {
        self.save(desk);
        if let Some(keeper) = &mut self.keeper {
            keeper.finish();
        }
    }

    /// What the status line says, and whether that is a problem.
    pub fn status(&self, visuals: &egui::Visuals) -> (String, Color32) {
        let calm = visuals.weak_text_color();
        match &self.state {
            State::Off => (
                format!("Projeler kaydedilmiyor. {LOST}"),
                visuals.warn_fg_color,
            ),
            State::Failed(reason) => (
                format!("Proje kaydedilemedi: {reason}. {LOST}"),
                visuals.error_fg_color,
            ),
            State::Idle => ("Projen kendiliğinden kaydedilir.".to_owned(), calm),
            State::Saving => ("Proje kaydediliyor...".to_owned(), calm),
            State::Saved => ("Proje kaydedildi.".to_owned(), calm),
        }
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.state, State::Failed(_))
    }

    /// Opens the dialog. Returns whether that happened.
    pub fn button(&mut self, ui: &mut egui::Ui) -> bool {
        let button = ui
            .add_enabled(self.keeper.is_some(), Button::new(NAME))
            .on_hover_text("Kayıtlı projeleri açar, kopyalar veya siler; yeni proje başlatır.")
            .on_disabled_hover_text("Projelerin saklanacağı klasör açılamadı.");
        if button.clicked() {
            // An old list could move while the user points at it.
            self.all = None;
            self.ask(Request::List);
            self.dialog = Some(Dialog::default());
        }
        button.clicked()
    }

    /// Shows the dialog if it is open.
    pub fn show(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let mut request = None;
        let modal = egui::Modal::new(egui::Id::unique("projects"))
            .frame(theme::dialog(ctx))
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                if self.is_waiting {
                    ui.disable();
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(NAME).heading());
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| {
                        let new = ui
                            .button("Yeni proje")
                            .on_hover_text("Boş bir proje açar. Şimdiki proje kayıtlı kalır.");
                        if new.clicked() {
                            request = Some(Request::New);
                        }
                    });
                });
                let hint = "Projeler kendiliğinden kaydedilir.";
                ui.label(RichText::new(hint).weak().small());
                for problem in dialog.problem.iter().chain(&self.list_problem) {
                    ui.colored_label(ui.visuals().error_fg_color, problem);
                }
                ui.separator();
                // Always as high, so that the dialog does not jump when the disk has answered.
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .min_scrolled_height(LIST_HEIGHT)
                    .max_height(LIST_HEIGHT)
                    .show(ui, |ui| {
                        let mut margin = egui::Margin::ZERO;
                        margin.right = BAR_MARGIN;
                        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                            let entries = self.all.as_deref();
                            let hint = match entries {
                                None => "Projeler okunuyor...",
                                Some([]) if self.list_problem.is_none() => {
                                    "Henüz kayıtlı proje yok. İlk klibi veya yazıyı eklediğinde \
                                     projen burada görünür."
                                }
                                Some(_) => "",
                            };
                            if !hint.is_empty() {
                                ui.label(RichText::new(hint).weak());
                            }
                            for entry in entries.unwrap_or_default() {
                                ui.push_id(&entry.file, |ui| {
                                    row(ui, entry, &mut dialog.doomed, &mut request);
                                });
                            }
                        });
                    });
                ui.separator();
                ui.button("Kapat").clicked()
            });
        dialog.is_leaving |= matches!(request, Some(Request::Open(_) | Request::New));
        // Not while waiting: what comes back would replace a project that can be changed again.
        let is_done = (modal.inner || modal.should_close()) && !self.is_waiting;
        if let Some(request) = request {
            self.ask(request);
        } else if is_done {
            self.dialog = None;
        }
    }
}

pub const NAME: &str = "Projeler";

/// One project with its buttons.
fn row(
    ui: &mut egui::Ui,
    entry: &Entry,
    doomed: &mut Option<OsString>,
    request: &mut Option<Request>,
) {
    let name = &entry.name;
    if doomed.as_ref() == Some(&entry.file) {
        ui.label(format!("“{name}” silinsin mi? Bu geri alınamaz."));
        if entry.is_open {
            let hint = "Bu proje şu an açık. Silinince yerine boş bir proje açılır.";
            ui.label(RichText::new(hint).weak().small());
        }
        ui.horizontal(|ui| {
            if ui.button("Evet, sil").clicked() {
                *doomed = None;
                *request = Some(Request::Delete(entry.file.clone()));
            }
            if ui.button("Hayır").clicked() {
                *doomed = None;
            }
        });
        ui.add_space(4.0);
        return;
    }
    let is_usable = entry.content.is_ok();
    let mut details = Vec::new();
    if entry.is_open {
        details.push("Şu an açık".to_owned());
    }
    if let Ok(frames) = entry.content {
        details.push(time::format(frames));
    }
    if let Some(modified) = entry.modified {
        details.push(ago(modified));
    }
    let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
    // From the right, so that a long name gets what is left.
    let right = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(size, right, |ui| {
        let why_not = if is_usable {
            "Bu proje zaten açık."
        } else {
            "Bu proje açılamıyor."
        };
        let open = ui
            .add_enabled(is_usable && !entry.is_open, Button::new("Aç"))
            .on_hover_text("Bu projeyi açar. Şimdiki proje kayıtlı kalır.")
            .on_disabled_hover_text(why_not);
        if open.clicked() {
            *request = Some(Request::Open(entry.file.clone()));
        }
        let copy = ui
            .add_enabled(is_usable, Button::new("Kopyasını oluştur"))
            .on_hover_text("Aynısından bir tane daha oluşturur; bu proje açık kalır.")
            .on_disabled_hover_text("Açılamayan proje kopyalanamaz.");
        if copy.clicked() {
            *request = Some(Request::Copy(entry.file.clone()));
        }
        let delete = ui.button("Sil").on_hover_text("Silmeden önce sorar.");
        if delete.clicked() {
            *doomed = Some(entry.file.clone());
        }
        let below = egui::Layout::top_down(egui::Align::Min);
        ui.with_layout(below, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(name).truncate());
            let details = RichText::new(details.join(" · ")).weak().small();
            ui.add(egui::Label::new(details).truncate());
        });
    });
    if let Err(reason) = &entry.content {
        let color = ui.visuals().error_fg_color;
        let text = format!("Açılamıyor: {reason}");
        ui.label(RichText::new(text).color(color).small());
    }
    ui.add_space(6.0);
}

/// How long ago that was. Needs no time zone.
fn ago(then: SystemTime) -> String {
    // A clock that was set back would give an error.
    let minutes = then.elapsed().unwrap_or_default().as_secs() / 60;
    let (hours, days) = (minutes / 60, minutes / (60 * 24));
    match (minutes, hours, days) {
        (0, ..) => "az önce değişti".to_owned(),
        (_, 0, _) => format!("{minutes} dakika önce değişti"),
        (_, _, 0) => format!("{hours} saat önce değişti"),
        (_, _, 1..30) => format!("{days} gün önce değişti"),
        (_, _, 30..365) => format!("{} ay önce değişti", days / 30),
        _ => format!("{} yıl önce değişti", days / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_in_words() {
        const DAY: u64 = 24 * 60 * 60;
        for (seconds, words) in [
            (0, "az önce değişti"),
            (59, "az önce değişti"),
            (60, "1 dakika önce değişti"),
            (3 * 3600 + 5, "3 saat önce değişti"),
            (DAY, "1 gün önce değişti"),
            (65 * DAY, "2 ay önce değişti"),
            (800 * DAY, "2 yıl önce değişti"),
        ] {
            let then = SystemTime::now() - Duration::from_secs(seconds);
            assert_eq!(ago(then), words);
        }
        let tomorrow = SystemTime::now() + Duration::from_secs(DAY);
        assert_eq!(ago(tomorrow), "az önce değişti");
    }
}
