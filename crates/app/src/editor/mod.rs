//! The editor: clips, texts and sounds on a timeline, with the settings of what is selected.

mod desk;
mod explain;
mod inspector;
mod live;
#[cfg(test)]
pub mod live_tests;
mod missing;
mod moving;
#[cfg(test)]
mod moving_tests;
mod pictures;
#[cfg(test)]
pub use pictures::tests as pictures_tests;
mod playback;
mod prepare;
#[cfg(test)]
pub mod project_tests;
mod projects;
mod shelf;
mod sources;
mod stage;
#[cfg(test)]
pub mod tests;
mod time;
mod timeline;
mod workshop;

use std::{path::PathBuf, sync::Arc, time::Duration};

use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers, RichText};
use sekans_config::ProjectConfig;
use sekans_project::{Project, SoundKind};

use crate::{
    export::{self, Exports, Subject},
    preview::fit_frame,
    theme,
    threads::wait_for,
    widgets::{self, TITLE_PADDING},
};
use desk::Desk;
pub use explain::explain;
use inspector::Inspector;
pub use live::Live;
use missing::Watch;
use moving::Mover;
pub use playback::Playback;
use projects::Projects;
pub use shelf::NAMELESS;
pub use sources::SystemFiles;
use sources::{FileKind, Files, Found, Search};
use timeline::Timeline;
pub use workshop::{SmallCopy, Workshop};

const PANEL_WIDTH: f32 = 400.0;
/// Height of the timeline with its buttons: a share of the window within these limits.
const TIMELINE_SHARE: f32 = 0.42;
const TIMELINE_HEIGHT: std::ops::RangeInclusive<f32> = 172.0..=280.0;
/// Wide enough for both of its names, so that the row does not move.
const PLAY_BUTTON_WIDTH: f32 = 84.0;
/// Space between buttons that do not belong together.
const GROUP_GAP: f32 = 12.0;
/// The moving bar while something is prepared.
const BAR_WIDTH: f32 = 60.0;
/// How often it moves.
const REFRESH: Duration = Duration::from_millis(33);
/// How often a bar with a known share grows.
const SLOW_REFRESH: Duration = Duration::from_millis(100);
/// The empty stage explains itself if it is at least as high.
const HINT_HEIGHT: f32 = 120.0;
/// Longest line of the message on the empty stage.
const MESSAGE_WIDTH: f32 = 300.0;

/// What can be added to the project.
#[derive(Clone, Copy, PartialEq)]
enum Addition {
    Game,
    File(FileKind),
    Text,
}

impl Addition {
    const ALL: [Self; 5] = [
        Self::Game,
        Self::File(FileKind::Video),
        Self::File(FileKind::Sound(SoundKind::Music)),
        Self::File(FileKind::Sound(SoundKind::Voice)),
        Self::Text,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Game => "Oyunu ekle",
            Self::File(FileKind::Video) => "Video ekle",
            Self::File(FileKind::Sound(SoundKind::Music)) => "Müzik ekle",
            Self::File(FileKind::Sound(SoundKind::Voice)) => "Ses kaydı ekle",
            Self::Text => "Yazı ekle",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::Game => "“Üret” ekranındaki oyunu, şu anki ayarlarıyla sona ekler.",
            Self::File(FileKind::Video) => "Bilgisayarındaki bir videoyu sona ekler.",
            Self::File(FileKind::Sound(SoundKind::Music)) => {
                "Bilgisayarındaki bir müziği imlecin olduğu yere ekler."
            }
            Self::File(FileKind::Sound(SoundKind::Voice)) => {
                "Bilgisayarındaki bir konuşma kaydını imlecin olduğu yere ekler."
            }
            Self::Text => "İmlecin olduğu yere 3 saniyelik bir yazı ekler.",
        }
    }
}

pub struct Editor {
    desk: Desk,
    timeline: Timeline,
    /// Moves the texts on the picture.
    mover: Mover,
    inspector: Inspector,
    live: Live,
    files: Arc<dyn Files>,
    /// Finds out how long the next clip or sound is.
    search: Option<Search>,
    projects: Projects,
    watch: Watch,
    /// Result of the last button, and the revision it belongs to.
    message: Option<(u64, String)>,
}

impl Editor {
    /// The projects are kept in `folder`. It is not touched before the editor is shown.
    pub fn new(files: Arc<dyn Files>, folder: Option<PathBuf>, live: Live) -> Self {
        Self {
            desk: Desk::new(Project::new("")),
            timeline: Timeline::new(),
            mover: Mover::default(),
            inspector: Inspector::default(),
            live,
            files,
            search: None,
            projects: Projects::new(folder),
            watch: Watch::default(),
            message: None,
        }
    }

    /// Plays or pauses.
    pub fn toggle(&mut self) {
        // The text in the hand would disappear at the end of its time.
        if !self.projects.is_waiting() && !self.mover.is_dragging() {
            self.desk.toggle();
        }
    }

    /// The other screen comes.
    pub fn leave(&mut self) {
        self.pause();
        // Much may have happened to the files before the user is back.
        self.look();
    }

    /// Looks again whether all files are there.
    pub fn look(&mut self) {
        self.watch.look();
    }

    /// What a video is made of, also while that is not possible.
    pub fn project(&self) -> &Project {
        self.desk.project()
    }

    /// Why no video can be made of the project right now.
    pub fn obstacle(&self) -> Option<&'static str> {
        if self.projects.is_waiting() {
            Some("Proje açılıyor; açılınca video üretebilirsin.")
        } else if self.desk.project().clips().is_empty() {
            Some("Önce bir klip ekle.")
        } else if self.lost_file().is_some() {
            Some("Projedeki bir dosya bulunamadı. Önce “Dosyayı bul”a basıp yerini göster.")
        } else {
            None
        }
    }

    /// Remembers a message until the next change.
    pub fn say(&mut self, message: impl Into<String>) {
        self.desk.forget_problem();
        self.message = Some((self.desk.revision(), message.into()));
    }

    /// Call it before the application closes. Waits until everything is saved.
    pub fn finish(&mut self) {
        self.pause();
        let search = self.search.take().and_then(Search::stop);
        self.projects.finish(&self.desk);
        self.live.finish();
        wait_for(search);
    }

    fn open(&mut self, project: Project) {
        self.desk = Desk::new(project);
        self.timeline = Timeline::new();
        self.mover = Mover::default();
        self.inspector = Inspector::default();
        self.search = None;
        self.watch = Watch::default();
        self.message = None;
        self.live.forget();
    }

    /// Picture and sound stand still.
    pub fn pause(&mut self) {
        self.desk.playback.pause();
        self.live.hush(&mut self.desk);
    }

    #[cfg(test)]
    pub fn seek(&mut self, frame: u64) {
        self.desk.seek(frame);
    }

    /// Call it before drawing.
    pub fn update(&mut self, ui: &egui::Ui) {
        if let Some(project) = self.projects.update(ui.ctx()) {
            self.open(project);
        }
        if self.projects.is_waiting() {
            // The project may be replaced, so nothing changes it any more.
            return;
        }
        // A drag stays one step: whatever was found waits for its end.
        let search = self.search.as_ref().filter(|_| !self.is_dragging());
        if let Some(outcome) = search.and_then(Search::outcome) {
            self.search = None;
            match outcome {
                Ok(Some(found)) => {
                    let is_new = !matches!(found, Found::Links(_));
                    self.desk.add(found);
                    if is_new {
                        self.timeline.fit();
                    }
                }
                Ok(None) => {}
                Err(problem) => self.desk.complain(problem),
            }
        }
        self.watch.update(ui, &mut self.desk, &self.files);
        self.shortcuts(ui);
        let now = ui.input(|input| input.time);
        self.desk.update(now);
        self.live.update(&mut self.desk, now);
        if self.desk.playback.is_playing() {
            ui.ctx().request_repaint();
        } else if self.search.is_some() {
            ui.ctx().request_repaint_after(REFRESH);
        } else if self.live.preparations.is_busy() {
            let frame = self.desk.playback.frame();
            let progress = self.live.preparations.progress(self.desk.project(), frame);
            let is_moving = progress.is_some_and(|(_, share, _)| share.is_none());
            let pause = if is_moving { REFRESH } else { SLOW_REFRESH };
            ui.ctx().request_repaint_after(pause);
        }
    }

    fn is_dragging(&self) -> bool {
        self.timeline.is_dragging() || self.mover.is_dragging()
    }

    /// Texts and dialogs keep their keys for themselves. So does the mouse while it drags.
    fn shortcuts(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let is_taken = ctx.text_edit_focused()
            || ctx.memory(|memory| !memory.allows_interaction(ui.layer_id()))
            || self.is_dragging();
        if is_taken {
            return;
        }
        let pressed = |modifiers: Modifiers, key: Key| {
            let shortcut = KeyboardShortcut::new(modifiers, key);
            ui.input_mut(|input| input.consume_shortcut(&shortcut))
        };
        // With Shift first: the other one would take it as well.
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || pressed(Modifiers::COMMAND, Key::Y)
        {
            self.desk.redo();
        }
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.desk.undo();
        }
        if pressed(Modifiers::NONE, Key::S) {
            self.desk.split();
        }
        if pressed(Modifiers::NONE, Key::Delete) {
            self.desk.delete_selected();
        }
        // Sliders and buttons use these keys when they have the keyboard.
        if self.timeline.has_keyboard() || ctx.memory(|memory| memory.focused().is_none()) {
            for (key, frames) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
                if pressed(Modifiers::NONE, key) {
                    self.desk.step(frames);
                }
            }
            for (key, frame) in [(Key::Home, 0), (Key::End, u64::MAX)] {
                if pressed(Modifiers::NONE, key) {
                    self.desk.seek(frame);
                }
            }
        }
    }

    /// `game` is what "Oyunu ekle" adds; `None` while its settings are wrong.
    pub fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        game: Option<&ProjectConfig>,
        exports: &mut Exports,
    ) {
        let spacing = ui.spacing().item_spacing.x;
        let width = |ui: &egui::Ui, names: &[&str]| -> f32 {
            let widths = names.iter().map(|name| theme::button_width(ui, name));
            widths.sum::<f32>() + spacing * names.len() as f32
        };
        let main = width(ui, &[export::NAME, export::QUEUE_NAME]) - spacing;
        let edits = width(ui, &["Böl", "Geri al", "Yinele"]) + 2.0 * GROUP_GAP;
        let additions = width(ui, &Addition::ALL.map(Addition::name));
        let projects = width(ui, &[projects::NAME]) + GROUP_GAP;
        let has_room = projects + additions + edits + main <= ui.available_width();
        ui.horizontal_top(|ui| {
            // The main button may have to cancel, whatever the project does.
            ui.add_enabled_ui(!self.projects.is_waiting(), |ui| {
                if self.projects.button(ui) {
                    self.pause();
                }
                ui.add_space(GROUP_GAP);
                if has_room {
                    for addition in Addition::ALL {
                        self.add_button(ui, addition, game);
                    }
                } else {
                    let menu = ui.menu_button("Ekle", |ui| {
                        for addition in Addition::ALL {
                            self.add_button(ui, addition, game);
                        }
                    });
                    menu.response
                        .on_hover_text("Oyun, video, ses ve yazı eklemek için.");
                }
                ui.add_space(GROUP_GAP);
                self.edit_buttons(ui);
            });
            let right = egui::Layout::right_to_left(egui::Align::Min);
            ui.with_layout(right, |ui| {
                let subject = Subject::Project(self.desk.project());
                let is_started = exports.button(ui, subject, self.obstacle());
                exports.queue_button(ui, subject, self.obstacle());
                if is_started {
                    self.pause();
                }
            });
        });
    }

    fn add_button(&mut self, ui: &mut egui::Ui, addition: Addition, game: Option<&ProjectConfig>) {
        let problem = if self.search.is_some() && addition != Addition::Text {
            Some("Önceki ekleme bitince kullanabilirsin.")
        } else if addition == Addition::Game && game.is_none() {
            Some("“Üret” ekranında düzeltilmesi gereken bir ayar var.")
        } else {
            None
        };
        let button = ui
            .add_enabled(problem.is_none(), Button::new(addition.name()))
            .on_hover_text(addition.help())
            .on_disabled_hover_text(problem.unwrap_or_default());
        if !button.clicked() {
            return;
        }
        self.desk.forget_problem();
        match (addition, game) {
            (Addition::Text, _) => self.desk.add_text(),
            (Addition::File(kind), _) => {
                self.pause();
                self.search = Some(Search::file(kind, Arc::clone(&self.files)));
            }
            (Addition::Game, Some(game)) => self.search = Some(Search::game(game.clone())),
            (Addition::Game, None) => {}
        }
    }

    fn edit_buttons(&mut self, ui: &mut egui::Ui) {
        let has_clips = !self.desk.project().clips().is_empty();
        let split = ui
            .add_enabled(has_clips, Button::new("Böl"))
            .on_hover_text("İmlecin altındaki klibi ikiye böler (S).")
            .on_disabled_hover_text("Önce bir klip ekle.");
        if split.clicked() {
            self.desk.split();
        }
        ui.add_space(GROUP_GAP);
        let undo = ui
            .add_enabled(self.desk.can_undo(), Button::new("Geri al"))
            .on_hover_text("Son değişikliği geri alır (Ctrl + Z).")
            .on_disabled_hover_text("Geri alınacak bir değişiklik yok.");
        if undo.clicked() {
            self.desk.undo();
        }
        let redo = ui
            .add_enabled(self.desk.can_redo(), Button::new("Yinele"))
            .on_hover_text("Geri aldığın değişikliği yeniden yapar (Ctrl + Y).")
            .on_disabled_hover_text("Yinelenecek bir değişiklik yok.");
        if redo.clicked() {
            self.desk.redo();
        }
    }

    /// One line: the last problem, what the last button did, or whether everything is saved.
    pub fn status_line(&self, ui: &mut egui::Ui) {
        let visuals = ui.visuals();
        let message = self
            .message
            .as_ref()
            .filter(|(revision, _)| *revision == self.desk.revision());
        let (text, color) = match (self.desk.problem(), message) {
            // Work that may get lost is worse than anything else.
            _ if self.projects.has_failed() => self.projects.status(visuals),
            (Some(problem), _) => (problem.to_owned(), visuals.error_fg_color),
            (None, Some((_, message))) => (message.to_owned(), visuals.weak_text_color()),
            (None, None) => self.projects.status(visuals),
        };
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).truncate());
    }

    /// Lets the user show where the file is now.
    fn find_file(&mut self, path: &str) {
        self.desk.forget_problem();
        self.pause();
        self.search = missing::find(&self.desk, path, Arc::clone(&self.files));
    }

    /// Above the settings: what the user has to know about the project or the selected item.
    fn notices(&mut self, ui: &mut egui::Ui) {
        if let Some(notice) = &self.projects.notice
            && widgets::notice(ui, notice, Button::new("Tamam"))
        {
            self.projects.notice = None;
        }
        let selected = self.desk.selected();
        let Some(path) = self.desk.missing_file(selected).map(str::to_owned) else {
            return;
        };
        let text = format!(
            "Dosya bulunamadı: {}\nTaşınmış, silinmiş veya adı değişmiş olabilir.",
            timeline::file_name(&path)
        );
        let is_idle = self.search.is_none();
        let clicked = ui
            .add_enabled_ui(is_idle, |ui| widgets::notice(ui, &text, find_button()))
            .inner;
        if clicked {
            self.find_file(&path);
        }
    }

    /// Everything between the toolbar and the status line.
    pub fn show(&mut self, ui: &mut egui::Ui, game: Option<&ProjectConfig>) {
        if self.projects.is_waiting() {
            ui.disable();
        }
        let gap = theme::GAP;
        let card = egui::Frame::new()
            .corner_radius(theme::CARD_RADIUS)
            .inner_margin(gap * 3 / 4);
        let height = (TIMELINE_SHARE * ui.available_height())
            .clamp(*TIMELINE_HEIGHT.start(), *TIMELINE_HEIGHT.end());
        let mut below = card.fill(theme::GROUND);
        below.outer_margin.top = gap * 3 / 4;
        egui::Panel::bottom("timeline")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(height)
            .frame(below)
            .show(ui, |ui| {
                self.playback_row(ui);
                self.timeline.show(ui, &mut self.desk);
            });

        let mut list = card.fill(theme::GROUND);
        list.inner_margin = egui::Margin::symmetric(gap - TITLE_PADDING as i8, 0);
        list.inner_margin.top = gap * 3 / 4;
        egui::Panel::left("selection")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(PANEL_WIDTH)
            .frame(list)
            .show(ui, |ui| {
                // Every item starts at its first setting.
                ui.push_id(format!("{:?}", self.desk.selected()), |ui| {
                    widgets::scrolling(ui, |ui| {
                        self.notices(ui);
                        let saved_name = self.projects.saved_name();
                        self.inspector.show(ui, &mut self.desk, saved_name);
                    });
                });
            });

        let mut stage = card.fill(theme::STAGE).inner_margin(gap / 2);
        stage.outer_margin.left = gap;
        egui::CentralPanel::default().frame(stage).show(ui, |ui| {
            let duration = self.desk.project().duration();
            if duration == 0 {
                self.empty_stage(ui, game);
                return;
            }
            let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
            let picture = fit_frame(area);
            let (mover, desk, live) = (&mut self.mover, &mut self.desk, &mut self.live);
            mover.update(ui, desk, live, area, picture);
            live.paint(ui, desk, picture);
            mover.paint(ui, desk, live, picture);
        });

        // A drag ends with the mouse button, typing with the text field.
        let is_changing =
            ui.input(|input| input.pointer.any_down()) || ui.ctx().text_edit_focused();
        if !is_changing {
            self.desk.end_drag();
        }
        // Half a name would become the name of a file.
        if !ui.memory(|memory| memory.has_focus(inspector::name_field())) {
            self.projects.save(&self.desk);
        }
        self.projects.show(ui.ctx());
    }

    fn empty_stage(&mut self, ui: &mut egui::Ui, game: Option<&ProjectConfig>) {
        // Only known once it was drawn.
        let id = egui::Id::unique("height of the empty stage");
        let has_room = ui.available_height() >= HINT_HEIGHT;
        let known: f32 = ui.data(|data| data.get_temp(id)).unwrap_or_default();
        ui.add_space(((ui.available_height() - known) / 2.0).max(0.0));
        let shown = ui.vertical_centered(|ui| {
            ui.set_max_width(MESSAGE_WIDTH.min(ui.available_width()));
            if self.projects.is_waiting() {
                ui.heading("Proje açılıyor...");
                return;
            }
            ui.heading("Videonun ilk klibini ekle");
            // The buttons are more important in the smallest window.
            if has_room {
                let hint =
                    "Klipler arka arkaya oynar. Üzerlerine yazı, müzik ve konuşma koyabilirsin.";
                ui.label(RichText::new(hint).weak());
            }
            ui.add_space(4.0);
            let names = [Addition::Game, Addition::File(FileKind::Video)];
            let width: f32 = names
                .iter()
                .map(|addition| theme::button_width(ui, addition.name()))
                .sum();
            ui.horizontal(|ui| {
                let free = ui.available_width() - width - ui.spacing().item_spacing.x;
                ui.add_space((free / 2.0).max(0.0));
                for addition in names {
                    self.add_button(ui, addition, game);
                }
            });
        });
        let height = shown.response.rect.height();
        if (height - known).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(id, height));
            ui.ctx().request_discard("centering the message");
        }
    }

    /// Above the timeline: playing, what is being prepared, and zooming.
    fn playback_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let duration = self.desk.project().duration();
            let is_playing = self.desk.playback.is_playing();
            let name = if is_playing { "Duraklat" } else { "Oynat" };
            let size = egui::vec2(PLAY_BUTTON_WIDTH, 0.0);
            let play = ui
                .add_enabled(duration > 0, Button::new(name).min_size(size))
                .on_hover_text("Oynatır veya durdurur (boşluk tuşu).")
                .on_disabled_hover_text("Önce bir klip ekle.");
            if play.clicked() {
                self.desk.toggle();
            }
            let now = time::format(self.desk.playback.frame());
            ui.label(format!("{now} / {}", time::format(duration)))
                .on_hover_text("İmlecin yeri ve videonun süresi: dakika:saniye,kare.");
            if let Some(search) = &self.search {
                ui.add_space(GROUP_GAP);
                ui.scope(|ui| {
                    ui.set_max_width(BAR_WIDTH);
                    theme::progress_bar(ui, None, search.name);
                });
                ui.label(RichText::new(search.name).weak().small());
                if ui.button("İptal").clicked() {
                    self.search = None;
                }
            }
            let lost = self.search.is_none().then(|| self.lost_file()).flatten();
            if self.search.is_none() {
                self.preparation(ui, lost.is_some());
            }
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                // From right to left, but read and reached from left to right.
                let width = 130.0;
                let size = egui::vec2(width, theme::CONTROL_HEIGHT);
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(size, left, |ui| {
                    self.timeline.zoom_buttons(ui, &self.desk);
                });
                let Some((path, text)) = lost else {
                    return;
                };
                ui.add_space(GROUP_GAP);
                if ui.add(find_button()).clicked() {
                    self.find_file(&path);
                }
                let color = ui.visuals().warn_fg_color;
                let text = RichText::new(text).color(color).small();
                ui.add(egui::Label::new(text).truncate());
            });
        });
    }

    /// What is being prepared for the preview, or why that did not work. Alone, the bar needs less
    /// room.
    fn preparation(&mut self, ui: &mut egui::Ui, is_short: bool) {
        const NAME: &str = "Önizleme hazırlanıyor";
        let (project, frame) = (self.desk.project(), self.desk.playback.frame());
        if let Some((source, share, count)) = self.live.preparations.progress(project, frame) {
            let mut help = format!(
                "Akıcı oynatmak için küçük bir kopya hazırlanıyor: {}.",
                timeline::source_name(source)
            );
            if count > 1 {
                help += &format!(" Sırada {} kaynak daha var.", count - 1);
            }
            help += " Bu sırada düzenlemeye devam edebilirsin.";
            ui.add_space(GROUP_GAP);
            ui.scope(|ui| {
                ui.set_max_width(BAR_WIDTH);
                theme::progress_bar(ui, share, NAME).on_hover_text(&help);
            });
            if !is_short {
                let label = egui::Label::new(RichText::new(NAME).weak().small());
                ui.add(label).on_hover_text(help);
            }
        } else if let Some((source, message)) = self.live.preparations.failure()
            && !is_short
        {
            let help = format!("{}: {message}", timeline::source_name(source));
            ui.add_space(GROUP_GAP);
            let text = RichText::new("Önizleme hazırlanamadı");
            ui.label(text.color(ui.visuals().warn_fg_color).small())
                .on_hover_text(help);
            let retry = ui
                .button("Yeniden dene")
                .on_hover_text("Önizlemeyi yeniden hazırlar.");
            if retry.clicked() {
                self.live.preparations.retry();
            }
        }
    }

    /// The first file that is missing, and what to say about it.
    fn lost_file(&self) -> Option<(String, String)> {
        if self.desk.missing.is_empty() {
            return None;
        }
        let mut lost = missing::used_files(self.desk.project());
        lost.retain(|file| self.desk.missing.contains(&file.path));
        let path = lost.first()?.path.clone();
        let mut text = format!("Dosya bulunamadı: {}", timeline::file_name(&path));
        if lost.len() > 1 {
            text += &format!(" ve {} dosya daha", lost.len() - 1);
        }
        Some((path, text))
    }
}

fn find_button() -> Button<'static> {
    Button::new("Dosyayı bul")
}
