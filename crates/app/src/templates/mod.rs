//! Saving settings under a name and getting them back.

pub mod file_name;
mod library;

use std::{ffi::OsString, path::PathBuf};

use eframe::egui::{self, Button, Key, RichText, TextEdit};
use sekans_config::ProjectConfig;

use crate::{settings::session::Session, theme};
pub use library::explain_folder;
use library::{Answer, Library, Request, Template};

const WIDTH: f32 = 380.0;
/// Leaves room for the rest of the dialog in the smallest window.
const LIST_HEIGHT: f32 = 260.0;
/// Keeps the buttons in the list away from its scroll bar.
const BAR_MARGIN: egui::Margin = egui::Margin {
    left: 0,
    right: 12,
    top: 0,
    bottom: 0,
};

/// Something for the rest of the window.
pub enum Event {
    Saved(String),
    Load(String, Box<ProjectConfig>),
}

pub struct Templates {
    /// `None` when templates cannot be stored.
    library: Option<Library>,
    all: Vec<Template>,
    /// Why the list may not be complete.
    list_problem: Option<String>,
    dialog: Option<Dialog>,
}

enum Dialog {
    Save(Draft),
    List {
        /// Waits for a yes.
        doomed: Option<OsString>,
        problem: Option<String>,
    },
}

/// A template that has no name yet.
struct Draft {
    name: String,
    config: Box<ProjectConfig>,
    is_new: bool,
    /// Waits for an answer from the disk.
    is_saving: bool,
    is_taken: bool,
    problem: Option<String>,
}

impl Templates {
    /// `wake` is called when the disk has answered.
    pub fn new(folder: Option<PathBuf>, wake: impl Fn() + Send + 'static) -> Self {
        let library = folder.and_then(|folder| Library::start(folder, wake).ok());
        if let Some(library) = &library {
            library.ask(Request::List);
        }
        Self {
            library,
            all: Vec::new(),
            list_problem: None,
            dialog: None,
        }
    }

    /// The buttons that open the dialogs.
    pub fn buttons(&mut self, ui: &mut egui::Ui, session: &Session) {
        let reason = if self.library.is_none() {
            "Şablonların saklanacağı klasör açılamadı."
        } else {
            "Önce soldaki “düzeltilmeli” yazan bölümdeki ayarları düzelt."
        };
        let can_save = self.library.is_some() && session.errors().is_empty();
        let save = ui
            .add_enabled(can_save, Button::new("Şablon kaydet"))
            .on_hover_text(
                "Şu anki bütün ayarları, yazılar ve şans numarası dahil, bir adla saklar.",
            )
            .on_disabled_hover_text(reason);
        if save.clicked() {
            self.dialog = Some(Dialog::Save(Draft {
                name: String::new(),
                config: Box::new(session.config().clone()),
                is_new: true,
                is_saving: false,
                is_taken: false,
                problem: None,
            }));
        }
        let has_list = !self.all.is_empty() || self.list_problem.is_some();
        let open = ui
            .add_enabled(has_list, Button::new("Şablonlar"))
            .on_hover_text("Hazır veya kendi sakladığın ayarları yükler.")
            .on_disabled_hover_text("Henüz şablon yok. “Şablon kaydet” ile ilkini oluştur.");
        if open.clicked() {
            // Files may have come or gone meanwhile.
            self.ask(Request::List);
            self.dialog = Some(Dialog::List {
                doomed: None,
                problem: None,
            });
        }
    }

    /// Shows the open dialog, if there is one.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Event> {
        let mut event = self.take_answers();
        let (mut request, mut is_done) = (None, false);
        match &mut self.dialog {
            None => {}
            Some(Dialog::Save(draft)) => {
                let modal = egui::Modal::new(egui::Id::unique("save template"))
                    .frame(theme::dialog(ctx))
                    .show(ctx, |ui| {
                        ui.set_width(WIDTH);
                        draft.show(ui, &mut request)
                    });
                is_done = modal.inner || modal.should_close();
            }
            Some(Dialog::List { doomed, problem }) => {
                let modal = egui::Modal::new(egui::Id::unique("templates"))
                    .frame(theme::dialog(ctx))
                    .show(ctx, |ui| {
                        ui.set_width(WIDTH);
                        ui.label(RichText::new("Şablonlar").heading());
                        let hint = "Yüklenen şablon bütün ayarların yerine geçer; “Geri al” ile \
                                dönebilirsin.";
                        ui.label(RichText::new(hint).weak().small());
                        for problem in problem.iter().chain(&self.list_problem) {
                            ui.colored_label(ui.visuals().error_fg_color, problem);
                        }
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .max_height(LIST_HEIGHT)
                            .show(ui, |ui| {
                                egui::Frame::new().inner_margin(BAR_MARGIN).show(ui, |ui| {
                                    for template in &self.all {
                                        if row(ui, template, doomed, &mut request)
                                            && let Ok(config) = &template.content
                                        {
                                            let config = Box::new(config.clone());
                                            event =
                                                Some(Event::Load(template.name.clone(), config));
                                        }
                                    }
                                });
                            });
                        ui.separator();
                        ui.button("Kapat").clicked()
                    });
                is_done =
                    modal.inner || modal.should_close() || matches!(event, Some(Event::Load(..)));
            }
        }
        if let Some(request) = request {
            self.ask(request);
        }
        if is_done {
            self.dialog = None;
        }
        event
    }

    fn ask(&self, request: Request) {
        if let Some(library) = &self.library {
            library.ask(request);
        }
    }

    fn take_answers(&mut self) -> Option<Event> {
        let mut event = None;
        while let Some(answer) = self.library.as_ref().and_then(Library::answer) {
            match (answer, &mut self.dialog) {
                (Answer::Listed(all, problem), dialog) => {
                    self.all = all;
                    self.list_problem = problem;
                    if self.all.is_empty()
                        && self.list_problem.is_none()
                        && let Some(Dialog::List { problem: None, .. }) = dialog
                    {
                        // The last one was deleted.
                        self.dialog = None;
                    }
                }
                (Answer::Saved(name), dialog) => {
                    if matches!(dialog, Some(Dialog::Save(draft)) if draft.is_saving) {
                        self.dialog = None;
                    }
                    event = Some(Event::Saved(name));
                }
                (Answer::Taken, Some(Dialog::Save(draft))) => {
                    draft.is_saving = false;
                    draft.is_taken = true;
                }
                (Answer::Failed(reason), Some(Dialog::Save(draft))) => {
                    draft.is_saving = false;
                    draft.problem = Some(reason);
                }
                (Answer::Failed(reason), Some(Dialog::List { problem, .. })) => {
                    *problem = Some(reason);
                }
                (Answer::Deleted, Some(Dialog::List { problem, .. })) => *problem = None,
                (Answer::Taken | Answer::Deleted | Answer::Failed(_), _) => {}
            }
        }
        event
    }
}

impl Draft {
    /// Whether the dialog is to be closed.
    fn show(&mut self, ui: &mut egui::Ui, request: &mut Option<Request>) -> bool {
        ui.label(RichText::new("Şablon kaydet").heading());
        let label = ui.label("Şablonun adı");
        let field = ui
            .add_enabled(
                !self.is_saving,
                TextEdit::singleline(&mut self.name)
                    .char_limit(file_name::MAX_CHARS)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
        if self.is_new {
            field.request_focus();
            self.is_new = false;
        }
        if field.changed() {
            self.is_taken = false;
            self.problem = None;
        }
        let has_name = file_name::encode(&self.name).is_some();
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));

        let warning = if self.is_taken {
            Some("Bu adda bir şablon zaten var. Başka bir ad yaz ya da üzerine yaz.")
        } else {
            self.problem.as_deref()
        };
        if let Some(warning) = warning {
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            // Enter never overwrites.
            let name = if self.is_taken {
                "Üzerine yaz"
            } else {
                "Kaydet"
            };
            let save = ui
                .add_enabled(has_name && !self.is_saving, Button::new(name))
                .on_disabled_hover_text("Önce bir ad yaz.");
            if save.clicked() || (entered && has_name && !self.is_taken && !self.is_saving) {
                self.is_saving = true;
                *request = Some(Request::Save {
                    name: self.name.clone(),
                    config: self.config.clone(),
                    overwrite: self.is_taken,
                });
            }
            ui.button("Vazgeç").clicked()
        })
        .inner
    }
}

/// One template. Whether it is to be loaded.
fn row(
    ui: &mut egui::Ui,
    template: &Template,
    doomed: &mut Option<OsString>,
    request: &mut Option<Request>,
) -> bool {
    let name = &template.name;
    let mut load = false;
    if template.file.is_some() && *doomed == template.file {
        ui.label(format!("“{name}” silinsin mi? Bu geri alınamaz."));
        ui.horizontal(|ui| {
            if ui.button("Evet, sil").clicked()
                && let Some(file) = doomed.take()
            {
                *request = Some(Request::Delete(file));
            }
            if ui.button("Hayır").clicked() {
                *doomed = None;
            }
        });
    } else {
        ui.horizontal(|ui| {
            // From the right, so that a long name gets what is left.
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(layout, |ui| {
                // On the right in every line, whether it can be deleted or not.
                load = ui
                    .add_enabled(template.content.is_ok(), Button::new("Yükle"))
                    .on_hover_text("Bütün ayarları, yazılar ve şans numarası dahil, getirir.")
                    .on_disabled_hover_text("Bu şablon açılamıyor.")
                    .clicked();
                if template.file.is_some() {
                    let delete = ui.button("Sil").on_hover_text("Silmeden önce sorar.");
                    if delete.clicked() {
                        doomed.clone_from(&template.file);
                    }
                }
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(layout, |ui| ui.add(egui::Label::new(name).truncate()));
            });
        });
        if let Err(reason) = &template.content {
            let text = format!("Açılamadı: {reason}");
            ui.label(
                RichText::new(text)
                    .color(ui.visuals().error_fg_color)
                    .small(),
            );
        }
        if let Some(change) = &template.change {
            ui.label(RichText::new(change).weak().small());
        }
    }
    ui.add_space(4.0);
    load
}
