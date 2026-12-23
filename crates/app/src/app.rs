//! The main window with its two screens: "Üret" makes a video of one game, "Düzenle" puts several
//! clips together. Buttons above, settings on the left, picture on the right, status below.

use std::{error::Error, sync::Arc, time::Duration};

use eframe::egui::{self, Key, Modifiers, RichText};

use crate::{
    editor::{Editor, Live, SystemFiles, Workshop},
    export::{self, Exports, News, Subject},
    panel::Panel,
    preview::Preview,
    settings::{
        random::{self, Rng},
        session::Session,
        store::{self, SaveState, Saver},
    },
    templates::{Event, Templates},
    theme, trial, widgets,
};

pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);
/// Fits a 1080p screen at 200 %: 960x540 points, minus the title bar and the taskbar.
pub const MIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(720.0, 430.0);
/// Height of the title bar and the taskbar of Windows, in points.
const SYSTEM_BARS: f32 = 84.0;

const PANEL_WIDTH: f32 = 400.0;
/// With less height than this between the buttons and the status line, the editor keeps it for its
/// stage and timeline, and the strip of the export has to do with one row.
const LOW: f32 = 480.0;
/// Width of the switch between the screens.
const PAGES_WIDTH: f32 = 148.0;
/// Extra space between buttons that do not belong together.
const BUTTON_GROUP_GAP: f32 = 12.0;
/// Folder of the templates, inside the one of the settings.
const TEMPLATES: &str = "sablonlar";
/// Folder of the projects of the editor, inside the one of the settings.
const PROJECTS: &str = "projeler";
/// Settings are written once nothing changed for this long.
const SAVE_PAUSE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Produce,
    Edit,
}

pub struct StudioApp {
    page: Page,
    preview: Preview,
    controls: Controls,
    editor: Editor,
    /// `None` when the settings cannot be stored.
    saver: Option<Saver>,
    saved_revision: u64,
    size_checked: bool,
}

impl StudioApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        theme::apply(&cc.egui_ctx);
        let state = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("eframe started without its wgpu renderer")?;

        let mut rng = Rng::from_system();
        let fresh = random::fresh(&mut rng);
        let folder = store::user_folder();
        let ctx = cc.egui_ctx.clone();
        let library = folder.as_ref().map(|folder| folder.join(TEMPLATES));
        let templates = Templates::new(library, move || ctx.request_repaint());
        let projects = folder.as_ref().map(|folder| folder.join(PROJECTS));
        let ctx = cc.egui_ctx.clone();
        let exports = Exports::new(move || ctx.request_repaint());
        let (config, notice, saver) = match folder {
            Some(folder) => {
                let loaded = store::load(&folder, fresh);
                let ctx = cc.egui_ctx.clone();
                let saver = loaded
                    .writable
                    .then(|| Saver::start(folder, SAVE_PAUSE, move || ctx.request_repaint()))
                    .transpose()?;
                (loaded.config, loaded.notice, saver)
            }
            None => {
                let notice = "Windows'un uygulama verisi klasörü bulunamadı; bu oturumdaki \
                              ayarlar kaydedilmeyecek.";
                (fresh, Some(notice.to_owned()), None)
            }
        };
        let workshop = Arc::new(Workshop::new(store::cache_folder()));
        let live = Live::new(state, &cc.egui_ctx, Arc::clone(&workshop))?;
        let files = SystemFiles::new(cc, workshop);
        let mut app = Self {
            page: Page::Produce,
            preview: Preview::new(state, cc.egui_ctx.clone())?,
            controls: Controls::new(config, rng, notice, templates, exports),
            editor: Editor::new(Arc::new(files), projects, live),
            saver,
            saved_revision: 0,
            size_checked: false,
        };
        // Keeps the lucky number of the first start.
        app.save();
        Ok(app)
    }

    fn save(&mut self) {
        if let Some(saver) = &mut self.saver {
            saver.save(self.controls.session.config());
        }
        self.saved_revision = self.controls.session.revision();
    }
}

impl eframe::App for StudioApp {
    /// Also called while the window is minimized.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.controls.exports.update(ctx);
        let news = self.controls.exports.take_news();
        if news.contains(&News::Opened) {
            self.preview.pause();
        }
        tell(self.page, &mut self.controls, &mut self.editor, news);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.size_checked {
            let monitor = ui.input(|input| input.viewport().monitor_size);
            if let Some(monitor) = monitor {
                self.size_checked = true;
                if !window_fits(monitor) && !trial::is_in_background() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                }
            }
        }

        // Before any button can take it for a click.
        if take_space(ui) {
            match self.page {
                Page::Produce => self.preview.toggle(),
                Page::Edit => self.editor.toggle(),
            }
        }

        let saving = self.saver.as_mut().map(|saver| saver.state().clone());
        let page = self.page;
        let (controls, editor) = (&mut self.controls, &mut self.editor);
        window(
            ui,
            &mut self.page,
            controls,
            editor,
            saving.as_ref(),
            |ui, session| self.preview.show(ui, session),
        );
        if page != self.page {
            self.preview.leave();
            self.editor.leave();
        }

        self.controls.dialogs(ui.ctx());
        begin_export(ui.ctx(), self.page, &mut self.controls, &self.editor);

        if self.controls.session.revision() != self.saved_revision {
            self.save();
        }
    }

    fn on_exit(&mut self) {
        if let Some(saver) = &mut self.saver {
            saver.finish();
        }
        self.editor.finish();
    }
}

/// Passes on what the export has to say. A message appears on the screen that is open.
fn tell(page: Page, controls: &mut Controls, editor: &mut Editor, news: Vec<News>) {
    for news in news {
        match (news, page) {
            (News::Opened, _) => editor.pause(),
            (News::ProjectFailed, _) => editor.look(),
            (News::Say(message), Page::Produce) => controls.say(message),
            (News::Say(message), Page::Edit) => editor.say(message),
        }
    }
}

/// Call it when everything had the chance to change the settings or the project.
fn begin_export(ctx: &egui::Context, page: Page, controls: &mut Controls, editor: &Editor) {
    match page {
        Page::Produce => controls.begin_export(ctx),
        Page::Edit => {
            let is_possible = editor.obstacle().is_none();
            let project = is_possible.then(|| Subject::Project(editor.project()));
            let (exports, rng) = (&mut controls.exports, &mut controls.rng);
            exports.begin(ctx, project, rng);
        }
    }
}

/// Draws the screen that is open. `preview` draws the game on the first one.
fn window(
    ui: &mut egui::Ui,
    page: &mut Page,
    controls: &mut Controls,
    editor: &mut Editor,
    saving: Option<&SaveState>,
    preview: impl FnOnce(&mut egui::Ui, &Session),
) {
    let gap = theme::GAP;
    let backdrop = egui::Frame::new().fill(theme::BACKDROP).inner_margin(gap);
    // The whole frame shows one screen, also when the switch is used in it.
    let shown = *page;
    if shown == Page::Edit {
        editor.update(ui);
    }
    egui::CentralPanel::default()
        .frame(backdrop)
        .show(ui, |ui| {
            let mut above = egui::Frame::new();
            above.inner_margin.bottom = gap * 3 / 4;
            egui::Panel::top("toolbar")
                .resizable(false)
                .show_separator_line(false)
                .frame(above)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let pages = [(Page::Produce, "Üret"), (Page::Edit, "Düzenle")];
                        let chosen = widgets::segments(ui, PAGES_WIDTH, None, Some(shown), &pages);
                        *page = chosen.unwrap_or(shown);
                        ui.add_space(BUTTON_GROUP_GAP);
                        match shown {
                            Page::Produce => controls.toolbar(ui),
                            Page::Edit => {
                                let game = controls.session.usable();
                                editor.toolbar(ui, game, &mut controls.exports);
                            }
                        }
                    });
                });

            let mut below = egui::Frame::new();
            below.inner_margin.top = gap / 2;
            egui::Panel::bottom("status")
                .resizable(false)
                .show_separator_line(false)
                .frame(below)
                .show(ui, |ui| match shown {
                    Page::Produce => controls.status_line(ui, saving),
                    Page::Edit => editor.status_line(ui),
                });

            match shown {
                Page::Produce => produce_page(ui, controls, preview),
                Page::Edit => {
                    let is_low = ui.available_height() < LOW;
                    let project = Subject::Project(editor.project());
                    export_strip(ui, &mut controls.exports, project, is_low);
                    editor.show(ui, controls.session.usable());
                }
            }
        });
}

/// What the export is doing, on both screens in the same place.
fn export_strip(ui: &mut egui::Ui, exports: &mut Exports, now: Subject, is_low: bool) {
    if !exports.has_strip() {
        return;
    }
    let gap = theme::GAP;
    let mut strip = egui::Frame::new()
        .fill(theme::GROUND)
        .corner_radius(theme::CARD_RADIUS);
    strip.inner_margin = egui::Margin::symmetric(gap, if is_low { gap / 4 } else { gap / 2 });
    strip.outer_margin.bottom = gap * 3 / 4;
    egui::Panel::top("export")
        .resizable(false)
        .show_separator_line(false)
        .frame(strip)
        .show(ui, |ui| exports.strip(ui, now, is_low));
}

/// Settings and preview of one game.
fn produce_page(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    preview: impl FnOnce(&mut egui::Ui, &Session),
) {
    let gap = theme::GAP;
    let card = egui::Frame::new()
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(gap);
    let game = Subject::Game(controls.session.config());
    export_strip(ui, &mut controls.exports, game, false);

    // The list scrolls all the way to the lower edge.
    let mut list = card.fill(theme::GROUND);
    list.inner_margin.top = gap * 3 / 4;
    list.inner_margin.bottom = 0;
    list.inner_margin.left -= widgets::TITLE_PADDING as i8;
    list.inner_margin.right -= widgets::TITLE_PADDING as i8;
    egui::Panel::left("settings")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(PANEL_WIDTH)
        .frame(list)
        .show(ui, |ui| {
            widgets::scrolling(ui, |ui| controls.panel(ui));
        });

    let mut stage = card.fill(theme::STAGE).inner_margin(gap / 2);
    stage.outer_margin.left = gap;
    egui::CentralPanel::default()
        .frame(stage)
        .show(ui, |ui| preview(ui, &controls.session));
}

/// Seconds after the window came to the front in which a pressed space bar may be one that was
/// held down for another window. Windows repeats a held key after half a second at first.
const HELD_FROM_BEFORE: f64 = 0.6;

/// The space bar since the window came to the front.
#[derive(Clone, Copy)]
struct Front {
    since: f64,
    /// It went down, and what follows tells whether it was new: then it comes up again. One that
    /// was held all the time repeats instead.
    is_unclear: bool,
}

/// Whether the space bar was pressed to play or pause.
///
/// It always means that, whichever button was used last; Enter works on buttons. Only in a text
/// it writes a space, and dialogs keep it for themselves.
pub fn take_space(ui: &egui::Ui) -> bool {
    let ctx = ui.ctx();
    let id = egui::Id::unique("space bar since the window came to the front");
    let now = ui.input(|input| input.time);
    let mut front = ctx.data(|data| data.get_temp(id)).unwrap_or(Front {
        since: f64::NEG_INFINITY,
        is_unclear: false,
    });
    let is_taken =
        ctx.text_edit_focused() || ctx.memory(|memory| !memory.allows_interaction(ui.layer_id()));
    front.is_unclear &= !is_taken;
    let mut pressed = false;
    ui.input_mut(|input| {
        input.events.retain(|event| match event {
            egui::Event::WindowFocused(_) => {
                front = Front {
                    since: now,
                    is_unclear: false,
                };
                true
            }
            egui::Event::Key {
                key: Key::Space,
                pressed: false,
                ..
            } => {
                pressed |= std::mem::take(&mut front.is_unclear);
                true
            }
            egui::Event::Key {
                key: Key::Space,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE && !is_taken => {
                // Holding it down does not count again.
                let is_first = !repeat;
                front.is_unclear = is_first && now - front.since < HELD_FROM_BEFORE;
                pressed |= is_first && !front.is_unclear;
                false
            }
            _ => true,
        });
    });
    ctx.data_mut(|data| data.insert_temp(id, front));
    pressed
}

/// Whether the window in its usual size leaves the bars of the system visible.
fn window_fits(monitor: egui::Vec2) -> bool {
    WINDOW_SIZE.x <= monitor.x && WINDOW_SIZE.y + SYSTEM_BARS <= monitor.y
}

/// Everything the user operates. Works without a graphics card.
struct Controls {
    session: Session,
    panel: Panel,
    rng: Rng,
    /// Stays until the user has read it.
    notice: Option<String>,
    /// Result of the last button, and the revision it belongs to.
    message: Option<(u64, String)>,
    templates: Templates,
    exports: Exports,
}

impl Controls {
    fn new(
        config: sekans_config::ProjectConfig,
        rng: Rng,
        notice: Option<String>,
        templates: Templates,
        exports: Exports,
    ) -> Self {
        Self {
            session: Session::new(config),
            panel: Panel::new(),
            rng,
            notice,
            message: None,
            templates,
            exports,
        }
    }

    fn panel(&mut self, ui: &mut egui::Ui) {
        if let Some(notice) = &self.notice
            && widgets::notice(ui, notice, egui::Button::new("Tamam"))
        {
            self.notice = None;
        }
        self.panel.show(ui, &mut self.session, &mut self.rng);
    }

    /// The main actions are on the right, everything else on the left.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let names = [export::NAME, export::QUEUE_NAME];
            let main: f32 = names
                .map(|name| theme::button_width(ui, name) + spacing)
                .iter()
                .sum();
            let others = ui.available_width() - main;
            // A second row rather than running into the main button.
            ui.allocate_ui(egui::vec2(others, theme::CONTROL_HEIGHT), |ui| {
                ui.horizontal_wrapped(|ui| self.other_actions(ui));
            });
            let right = egui::Layout::right_to_left(egui::Align::Min);
            ui.with_layout(right, |ui| {
                let obstacle = "Önce soldaki “düzeltilmeli” yazan bölümdeki ayarları düzelt.";
                let obstacle = self.session.usable().is_none().then_some(obstacle);
                let game = Subject::Game(self.session.config());
                self.exports.button(ui, game, obstacle);
                self.exports.queue_button(ui, game, obstacle);
            });
        });
    }

    fn other_actions(&mut self, ui: &mut egui::Ui) {
        let shuffle = ui.button("Rastgele").on_hover_text(
            "Yeni bir şans numarası ve güzel sonuç veren oyun ayarları seçer; yazılar, ses ve \
             görünüm değişmez.",
        );
        if shuffle.clicked() {
            let config = random::shuffled(self.session.config(), &mut self.rng);
            self.session.replace(config);
            self.say("Rastgele ayarlar seçildi. “Geri al” öncekine döndürür.");
        }
        let undo = ui
            .add_enabled(self.session.can_undo(), egui::Button::new("Geri al"))
            .on_hover_text("Son değişikliği geri alır.")
            .on_disabled_hover_text("Geri alınacak bir değişiklik yok.");
        if undo.clicked() {
            self.session.undo();
            self.say("Son değişiklik geri alındı.");
        }
        ui.add_space(BUTTON_GROUP_GAP);
        self.templates.buttons(ui, &self.session);
        ui.add_space(BUTTON_GROUP_GAP);
        let reset = ui
            .add(theme::quiet_button("Varsayılana dön"))
            .on_hover_text("Yazılar ve ses dahil bütün ayarları baştaki hâline getirir.");
        if reset.clicked() {
            self.session.replace(random::fresh(&mut self.rng));
            self.say("Varsayılan ayarlara dönüldü. “Geri al” öncekine döndürür.");
        }
    }

    fn status_line(&self, ui: &mut egui::Ui, saving: Option<&SaveState>) {
        let (text, color) = self.status(ui.visuals(), saving);
        ui.label(RichText::new(text).color(color).small());
    }

    /// Call it when everything had the chance to change the settings.
    fn begin_export(&mut self, ctx: &egui::Context) {
        let game = self.session.usable().map(Subject::Game);
        self.exports.begin(ctx, game, &mut self.rng);
    }

    /// Windows on top of everything else.
    fn dialogs(&mut self, ctx: &egui::Context) {
        match self.templates.show(ctx) {
            Some(Event::Saved(name)) => self.say(format!("“{name}” şablonu kaydedildi.")),
            Some(Event::Load(name, config)) => {
                self.session.replace(*config);
                self.say(format!(
                    "“{name}” yüklendi; şans numarası da şablondan geldi. Aynı ayarlarla başka \
                     bir video için “Yeni numara”ya bas. “Geri al” öncekine döndürür."
                ));
            }
            None => {}
        }
        self.exports.panel(ctx);
        self.exports.question(ctx);
    }

    /// Remembers a message until the next change.
    fn say(&mut self, message: impl Into<String>) {
        self.message = Some((self.session.revision(), message.into()));
    }

    /// The most important thing to know right now.
    fn status(
        &self,
        visuals: &egui::Visuals,
        saving: Option<&SaveState>,
    ) -> (String, egui::Color32) {
        let calm = visuals.weak_text_color();
        let lost = "Uygulama kapanınca değişiklikler kaybolur.";
        match (saving, self.session.errors().len()) {
            (None, _) => (
                format!("Ayarlar kaydedilmiyor. {lost}"),
                visuals.warn_fg_color,
            ),
            (Some(SaveState::Failed(reason)), _) => (
                format!("Ayarlar kaydedilemedi: {reason}. {lost}"),
                visuals.error_fg_color,
            ),
            (Some(_), 1..) => (
                "Bazı ayarlar birbirine uymuyor; soldaki “düzeltilmeli” yazan bölüm düzelince \
                 video üretebilirsin. Değişikliklerin saklanıyor."
                    .to_owned(),
                visuals.error_fg_color,
            ),
            (Some(state), 0) => match (&self.message, state) {
                (Some((revision, message)), _) if *revision == self.session.revision() => {
                    (message.clone(), calm)
                }
                (_, SaveState::Saving) => ("Ayarlar kaydediliyor...".to_owned(), calm),
                _ => ("Ayarlar kaydedildi.".to_owned(), calm),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod producing;

    use sekans_config::ProjectConfig;

    use super::*;
    use crate::{
        editor,
        screen::Screen,
        settings::{ball_mut, store::tests::TestFolder},
    };

    fn controls_with(
        config: ProjectConfig,
        notice: Option<String>,
        templates: Templates,
    ) -> Controls {
        let exports = export::tests::scripted().0;
        Controls::new(config, Rng::new(1), notice, templates, exports)
    }

    #[test]
    fn small_screens_start_with_a_maximized_window() {
        let full_hd = egui::vec2(1920.0, 1080.0);
        assert!(window_fits(full_hd));
        assert!(!window_fits(full_hd / 1.5));
        assert!(!window_fits(full_hd / 2.0));
        let room = full_hd / 2.0 - egui::vec2(0.0, SYSTEM_BARS);
        assert!(MIN_WINDOW_SIZE.x <= room.x && MIN_WINDOW_SIZE.y <= room.y);
    }

    #[test]
    fn the_status_tells_the_most_important_thing() {
        let visuals = egui::Visuals::dark();
        let mut config = ProjectConfig::default();
        let new = |config| controls_with(config, None, Templates::new(None, || {}));
        let status = |controls: &Controls, saving| controls.status(&visuals, saving).0;

        let mut controls = new(config.clone());
        assert_eq!(
            status(&controls, Some(&SaveState::Saved)),
            "Ayarlar kaydedildi."
        );
        controls.say("Mesaj");
        assert_eq!(status(&controls, Some(&SaveState::Saving)), "Mesaj");
        assert!(status(&controls, None).contains("kaybolur"));

        ball_mut(&mut config).ball_radius = 18.0;
        let controls = new(config);
        assert!(status(&controls, Some(&SaveState::Saved)).contains("uymuyor"));
        let failed = SaveState::Failed("diskte yer yok".to_owned());
        assert!(status(&controls, Some(&failed)).contains("diskte yer yok"));
    }

    #[test]
    fn the_buttons_change_the_settings_and_undo_brings_them_back() {
        let mut start = ProjectConfig::default();
        start.texts.title = "Benim başlığım".to_owned();
        let controls = controls_with(
            start.clone(),
            Some("Bilgi".to_owned()),
            Templates::new(None, || {}),
        );
        let mut screen = Screen::new(controls, |controls, ui| {
            controls.toolbar(ui);
            controls.panel(ui);
            controls.status_line(ui, Some(&SaveState::Saved));
        });
        assert!(screen.is_disabled("Geri al"));
        assert!(screen.is_disabled("Şablon kaydet"));
        screen.click("Şablon kaydet");
        assert_eq!(screen.state.session.config(), &start);

        screen.click("Rastgele");
        let shuffled = screen.state.session.config().clone();
        assert_ne!(shuffled.mode, start.mode);
        assert_eq!(shuffled.texts, start.texts);
        screen.click("Varsayılana dön");
        let reset = screen.state.session.config();
        assert_eq!(reset.texts, ProjectConfig::default().texts);
        screen.click("Geri al");
        assert_eq!(screen.state.session.config(), &shuffled);
        screen.click("Geri al");
        assert_eq!(screen.state.session.config(), &start);
        assert!(screen.is_disabled("Geri al"));

        assert!(screen.shows("Bilgi"));
        screen.click("Tamam");
        assert!(!screen.shows("Bilgi"));
    }

    /// Everything but the preview; the space bar is only counted.
    struct Desk {
        controls: Controls,
        toggles: u32,
    }

    fn desk(templates: Templates) -> Screen<Desk> {
        let config = ProjectConfig::default();
        let desk = Desk {
            controls: controls_with(config, None, templates),
            toggles: 0,
        };
        Screen::with_width(MIN_WINDOW_SIZE.x, desk, |desk, ui| {
            desk.toggles += u32::from(take_space(ui));
            desk.controls.toolbar(ui);
            desk.controls.panel(ui);
            desk.controls.status_line(ui, Some(&SaveState::Saved));
            desk.controls.dialogs(ui.ctx());
        })
    }

    fn space(pressed: bool) -> egui::Event {
        egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn the_space_bar_leaves_the_focused_button_alone() {
        let mut screen = desk(Templates::new(None, || {}));
        let button = screen.bounds("Yeni numara");
        let mut steps = 0;
        while screen.focused() != Some(button) {
            screen.press(Key::Tab);
            steps += 1;
            assert!(steps < 200, "never gets there");
        }
        let seed = |screen: &Screen<Desk>| screen.state.controls.session.config().seed;
        let start = seed(&screen);
        for toggles in 1..=3 {
            screen.press(Key::Space);
            assert_eq!((seed(&screen), screen.state.toggles), (start, toggles));
        }
        assert_eq!(screen.focused(), Some(button));
        screen.press(Key::Enter);
        assert_ne!(seed(&screen), start);
        assert_eq!(screen.state.toggles, 3);
    }

    #[test]
    fn a_space_bar_held_for_another_window_does_not_pause() {
        let mut screen = desk(Templates::new(None, || {}));
        // Held down, it counts once.
        for _ in 0..5 {
            screen.frame(vec![space(true)]);
        }
        assert_eq!(screen.state.toggles, 1);
        // egui forgets held keys when the window changes, so the next repetition looks new.
        screen.frame(vec![egui::Event::WindowFocused(false)]);
        screen.frame(vec![egui::Event::WindowFocused(true)]);
        for _ in 0..5 {
            screen.frame(vec![space(true)]);
        }
        assert_eq!(screen.state.toggles, 1);
        screen.frame(vec![space(false)]);
        screen.press(Key::Space);
        assert_eq!(screen.state.toggles, 2);
    }

    #[test]
    fn a_new_press_right_after_the_window_came_to_the_front_counts() {
        let mut screen = desk(Templates::new(None, || {}));
        for toggles in 1..=3 {
            screen.frame(vec![egui::Event::WindowFocused(true)]);
            screen.press(Key::Space);
            assert_eq!(screen.state.toggles, toggles);
        }
        // All within one frame.
        let focus = egui::Event::WindowFocused(true);
        screen.frame(vec![focus.clone(), space(true), space(false)]);
        assert_eq!(screen.state.toggles, 4);
        // Held for another window and let go here, without a repetition in between.
        screen.frame(vec![focus]);
        screen.frame(vec![space(false)]);
        assert_eq!(screen.state.toggles, 4);
    }

    /// Lets the disk work until this text is there, or gone.
    fn wait(screen: &mut Screen<Desk>, text: &str, is_there: bool) {
        for _ in 0..2000 {
            if screen.shows(text) == is_there {
                // A dialog needs a moment to find its place.
                screen.frame(vec![]);
                screen.frame(vec![]);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            screen.frame(vec![]);
        }
        panic!("{text}: {is_there}");
    }

    fn write(screen: &mut Screen<Desk>, text: &str) {
        screen.frame(vec![egui::Event::Text(text.to_owned())]);
    }

    #[test]
    fn templates_are_saved_loaded_and_deleted_in_their_dialogs() {
        let folder = TestFolder::new();
        let mut screen = desk(Templates::new(Some(folder.0.clone()), || {}));
        let seed = |screen: &Screen<Desk>| screen.state.controls.session.config().seed;
        // Only the saved one can be deleted, so that tells its line.
        let load = |screen: &mut Screen<Desk>| {
            let (x, y) = (
                screen.bounds("Yükle").center().x,
                screen.bounds("Sil").center().y,
            );
            screen.click_at(egui::pos2(x, y));
        };
        // Some come with Sekans.
        for _ in 0..2000 {
            if !screen.is_disabled("Şablonlar") {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            screen.frame(vec![]);
        }
        assert!(!screen.is_disabled("Şablonlar"));

        // The name can be typed at once, with a space in it, and Enter saves.
        screen.click("Şablon kaydet");
        wait(&mut screen, "Vazgeç", true);
        assert!(screen.is_disabled("Kaydet"));
        write(&mut screen, "Neon");
        screen.press(Key::Space);
        write(&mut screen, " gece");
        assert_eq!(screen.state.toggles, 0);
        let first = seed(&screen);
        screen.press(Key::Enter);
        wait(&mut screen, "Vazgeç", false);
        assert!(screen.shows("“Neon gece” şablonu kaydedildi."));

        // The same name again: Enter never overwrites, the button does.
        screen.click("Yeni numara");
        let second = seed(&screen);
        assert_ne!(second, first);
        screen.click("Şablon kaydet");
        wait(&mut screen, "Vazgeç", true);
        write(&mut screen, "neon GECE");
        screen.press(Key::Enter);
        wait(&mut screen, "Üzerine yaz", true);
        let taken = "Bu adda bir şablon zaten var. Başka bir ad yaz ya da üzerine yaz.";
        assert!(screen.shows(taken));
        screen.press(Key::Enter);
        assert!(screen.shows(taken));
        screen.click("Vazgeç");
        wait(&mut screen, "Vazgeç", false);

        // Loading brings the first number, because nothing was overwritten.
        screen.click("Şablonlar");
        wait(&mut screen, "Sil", true);
        load(&mut screen);
        wait(&mut screen, "Kapat", false);
        assert_eq!(seed(&screen), first);
        screen.click("Geri al");
        assert_eq!(seed(&screen), second);

        // Now it is overwritten.
        screen.click("Şablon kaydet");
        wait(&mut screen, "Vazgeç", true);
        write(&mut screen, "Neon gece");
        screen.press(Key::Enter);
        wait(&mut screen, "Üzerine yaz", true);
        screen.click("Üzerine yaz");
        wait(&mut screen, "Vazgeç", false);
        screen.click("Yeni numara");
        screen.click("Şablonlar");
        wait(&mut screen, "Sil", true);
        load(&mut screen);
        wait(&mut screen, "Kapat", false);
        assert_eq!(seed(&screen), second);

        // Deleting asks first.
        let files = || std::fs::read_dir(&folder.0).unwrap().count();
        screen.click("Şablonlar");
        wait(&mut screen, "Sil", true);
        screen.click("Sil");
        wait(
            &mut screen,
            "“Neon gece” silinsin mi? Bu geri alınamaz.",
            true,
        );
        screen.click("Hayır");
        wait(&mut screen, "Sil", true);
        assert_eq!(files(), 1);
        screen.click("Sil");
        wait(&mut screen, "Evet, sil", true);
        screen.click("Evet, sil");
        wait(&mut screen, "Neon gece", false);
        assert_eq!(files(), 0);
        assert!(screen.shows("1000 Top") && !screen.shows("Sil"));
        screen.click("Kapat");
        assert_eq!(seed(&screen), second, "the settings stay");
    }

    /// Both screens without the preview.
    struct Whole {
        page: Page,
        controls: Controls,
        editor: Editor,
    }

    fn whole(size: egui::Vec2, page: Page, editor: Editor) -> Screen<Whole> {
        let config = ProjectConfig::default();
        let controls = controls_with(config, None, Templates::new(None, || {}));
        let whole = Whole {
            page,
            controls,
            editor,
        };
        let mut screen = Screen::with_width(size.x, whole, draw);
        screen.set_height(size.y);
        screen
    }

    fn draw(whole: &mut Whole, ui: &mut egui::Ui) {
        let Whole {
            page,
            controls,
            editor,
        } = whole;
        controls.exports.update(ui.ctx());
        let news = controls.exports.take_news();
        tell(*page, controls, editor, news);
        let saved = Some(&SaveState::Saved);
        window(ui, page, controls, editor, saved, |_, _| {});
        controls.dialogs(ui.ctx());
        begin_export(ui.ctx(), *page, controls, editor);
    }

    fn wait_for(screen: &mut Screen<Whole>, text: &str) {
        for _ in 0..2000 {
            if screen.shows(text) {
                screen.frame(vec![]);
                screen.frame(vec![]);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            screen.frame(vec![]);
        }
        panic!("{text}");
    }

    #[test]
    fn the_switch_opens_the_other_screen() {
        let mut screen = whole(WINDOW_SIZE, Page::Produce, editor::tests::editor());
        assert!(screen.shows("Rastgele") && !screen.shows("Sığdır"));
        screen.click("Düzenle");
        screen.frame(vec![]);
        assert_eq!(screen.state.page, Page::Edit);
        assert!(!screen.shows("Rastgele") && screen.shows("Sığdır"));
        screen.click("Üret");
        screen.frame(vec![]);
        assert!(screen.shows("Rastgele") && !screen.shows("Sığdır"));
    }

    #[test]
    fn a_game_with_wrong_settings_is_not_added() {
        let mut screen = whole(WINDOW_SIZE, Page::Edit, editor::tests::editor());
        assert!(!screen.is_disabled("Oyunu ekle"));
        let mut config = ProjectConfig::default();
        ball_mut(&mut config).ball_radius = 18.0;
        screen.state.controls.session.replace(config);
        screen.frame(vec![]);
        assert!(screen.is_disabled("Oyunu ekle"));
    }

    #[test]
    fn nothing_sticks_out_of_the_smallest_window() {
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, MIN_WINDOW_SIZE);
        let inside = window.shrink(f32::from(theme::GAP) - 0.5);
        for page in [Page::Produce, Page::Edit] {
            for (editor, is_lossy) in [
                (editor::tests::editor(), false),
                (editor::tests::filled(), false),
                (editor::project_tests::lossy(), page == Page::Edit),
            ] {
                let mut screen = whole(MIN_WINDOW_SIZE, page, editor);
                if is_lossy {
                    wait_for(&mut screen, "Dosyayı bul");
                }
                let controls = screen.controls();
                assert!(controls.len() > 10);
                for (name, place) in &controls {
                    // The settings scroll up and down.
                    assert!(
                        inside.x_range().contains(place.left())
                            && inside.x_range().contains(place.right()),
                        "{name}: {place:?}"
                    );
                }
                let fixed: &[_] = match page {
                    Page::Produce => &[
                        "Üret",
                        "Düzenle",
                        "Varsayılana dön",
                        "Sıraya ekle",
                        "Video üret",
                    ],
                    Page::Edit => &[
                        "Üret",
                        "Projeler",
                        "Ekle",
                        "Böl",
                        "Geri al",
                        "Yinele",
                        "Sıraya ekle",
                        "Video üret",
                        "Oynat",
                        "Uzaklaştır",
                        "Yakınlaştır",
                        "Sığdır",
                        "Oynatma imleci",
                    ],
                };
                let lossy = is_lossy.then_some("Dosyayı bul");
                let fixed = fixed.iter().copied().chain(lossy);
                let mut places: Vec<_> = fixed.map(|name| screen.bounds(name)).collect();
                for place in &places {
                    assert!(inside.contains_rect(*place), "{place:?}");
                }
                while let Some(place) = places.pop() {
                    assert!(
                        !places
                            .iter()
                            .any(|other| other.shrink(0.5).intersects(place)),
                        "{place:?}"
                    );
                }
            }
        }
    }

    /// Writes pictures of the editor to the folder in `SEKANS_TEST_PICTURE_FOLDER`.
    #[test]
    #[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
    fn pictures_of_the_editor() {
        let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
        let folder = std::path::PathBuf::from(folder);
        let gpu = sekans_render::Gpu::headless().unwrap();
        let first = "Klip 1: Top Katlama, 0:10,00";
        let clip = Some(first);
        let text = Some("Yazı: Kaç top olacak?, 0:04,00");
        let voice = Some("Konuşma: giriş.wav, 0:03,20");
        let (empty, filled, long) = (
            editor::tests::editor as fn() -> Editor,
            editor::tests::filled as fn() -> Editor,
            editor::tests::long as fn() -> Editor,
        );
        for (name, size, page, editor, item) in [
            ("1-bos", WINDOW_SIZE, Page::Edit, empty, None),
            ("2-dolu", WINDOW_SIZE, Page::Edit, filled, None),
            ("3-klip-secili", WINDOW_SIZE, Page::Edit, filled, clip),
            ("4-yazi-secili", WINDOW_SIZE, Page::Edit, filled, text),
            ("5-konusma-secili", WINDOW_SIZE, Page::Edit, filled, voice),
            ("6-en-kucuk-bos", MIN_WINDOW_SIZE, Page::Edit, empty, None),
            ("7-en-kucuk-dolu", MIN_WINDOW_SIZE, Page::Edit, filled, clip),
            ("8-uzun-proje", WINDOW_SIZE, Page::Edit, long, None),
            ("9-uret", WINDOW_SIZE, Page::Produce, empty, None),
            (
                "10-uret-en-kucuk",
                MIN_WINDOW_SIZE,
                Page::Produce,
                empty,
                None,
            ),
        ] {
            let mut screen = whole(size, page, editor());
            if let Some(item) = item {
                screen.click(item);
            }
            if page == Page::Edit && item != clip {
                for _ in 0..90 {
                    screen.press(Key::ArrowRight);
                }
            }
            screen.frame(vec![]);
            screen.save_picture(&gpu, size.y, &folder.join(format!("{name}.png")));
        }
        // While a clip is dragged, and with a message.
        let mut screen = whole(WINDOW_SIZE, Page::Edit, filled());
        screen.press(Key::S);
        let from = screen.bounds(first).center();
        screen.hold(from, from + egui::vec2(520.0, 0.0));
        screen.save_picture(
            &gpu,
            WINDOW_SIZE.y,
            &folder.join("11-surukleme-ve-hata.png"),
        );
        let mut screen = whole(MIN_WINDOW_SIZE, Page::Edit, filled());
        screen.click("Ekle");
        screen.frame(vec![]);
        screen.save_picture(&gpu, MIN_WINDOW_SIZE.y, &folder.join("12-ekle-menusu.png"));
    }

    /// Writes pictures of the projects to the folder in `SEKANS_TEST_PICTURE_FOLDER`.
    #[test]
    #[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
    fn pictures_of_the_projects() {
        let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
        let folder = std::path::PathBuf::from(folder);
        let gpu = sekans_render::Gpu::headless().unwrap();
        for (size, suffix) in [(WINDOW_SIZE, ""), (MIN_WINDOW_SIZE, "-en-kucuk")] {
            let save = |screen: &Screen<Whole>, name: &str| {
                let path = folder.join(format!("{name}{suffix}.png"));
                screen.save_picture(&gpu, size.y, &path);
            };
            let home = TestFolder::new();
            editor::project_tests::fill(&home.0);
            let editor = editor::project_tests::editor_in(&home.0, &Arc::default());
            let mut screen = whole(size, Page::Edit, editor);
            wait_for(&mut screen, "Proje kaydedildi.");
            save(&screen, "1-renkli-cizelge");
            screen.click("Projeler");
            wait_for(&mut screen, "Yarım kalan");
            save(&screen, "2-proje-listesi");
            let name = screen.bounds("Kanal tanıtımı").center().y;
            let controls = screen.controls();
            let place = controls
                .iter()
                .find(|(text, place)| text == "Sil" && (place.center().y - name).abs() < 16.0);
            screen.click_at(place.unwrap().1.center());
            screen.frame(vec![]);
            save(&screen, "3-silme-sorusu");

            let mut screen = whole(size, Page::Edit, editor::project_tests::lossy());
            wait_for(&mut screen, "Dosyayı bul");
            save(&screen, "4-kayip-dosya");
            screen.click("Klip 2: Dosya bulunamadı: tatil.mp4, 0:03,20");
            screen.frame(vec![]);
            save(&screen, "5-kayip-dosya-secili");
        }
    }

    /// Writes pictures of the preview to the folder in `SEKANS_TEST_PICTURE_FOLDER`.
    #[test]
    #[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
    fn pictures_of_the_preview() {
        let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
        let folder = std::path::PathBuf::from(folder);
        let gpu = sekans_render::Gpu::headless().unwrap();
        for (size, suffix) in [(WINDOW_SIZE, ""), (MIN_WINDOW_SIZE, "-en-kucuk")] {
            let home = TestFolder::new();
            let (editor, picture) = editor::live_tests::shown(&gpu, &home);
            let mut screen = whole(size, Page::Edit, editor);
            screen.native = Some(picture);
            let save = |screen: &Screen<Whole>, name: &str| {
                let path = folder.join(format!("{name}{suffix}.png"));
                screen.save_picture(&gpu, size.y, &path);
            };
            let settle = |screen: &mut Screen<Whole>| {
                for _ in 0..60 {
                    std::thread::sleep(Duration::from_millis(5));
                    screen.frame(vec![]);
                }
            };
            wait_for(&mut screen, "Önizleme hazırlanıyor");
            settle(&mut screen);
            save(&screen, "1-hazirlaniyor");
            while screen.shows("Önizleme hazırlanıyor") {
                settle(&mut screen);
            }
            for (frame, name) in [
                (100, "2-video"),
                (700, "3-oyun"),
                (1000, "4-yakinlastirilmis"),
                (1300, "5-bozuk-dosya"),
            ] {
                screen.state.editor.seek(frame);
                settle(&mut screen);
                save(&screen, name);
            }
        }
    }

    /// Writes pictures of a text that is moved to the folder in `SEKANS_TEST_PICTURE_FOLDER`.
    #[test]
    #[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
    fn pictures_of_a_moved_text() {
        const TEXT: &str = "Yazı: Kaç top olacak?";
        let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
        let folder = std::path::PathBuf::from(folder);
        let gpu = sekans_render::Gpu::headless().unwrap();
        for (size, suffix) in [(WINDOW_SIZE, ""), (MIN_WINDOW_SIZE, "-en-kucuk")] {
            let home = TestFolder::new();
            let (editor, picture) = editor::live_tests::shown(&gpu, &home);
            let mut screen = whole(size, Page::Edit, editor);
            screen.native = Some(picture);
            let save = |screen: &Screen<Whole>, name: &str| {
                let path = folder.join(format!("{name}{suffix}.png"));
                screen.save_picture(&gpu, size.y, &path);
            };
            let settle = |screen: &mut Screen<Whole>| {
                for _ in 0..60 {
                    std::thread::sleep(Duration::from_millis(5));
                    screen.frame(vec![]);
                }
            };
            save(&screen, "1-hazir-degil");
            while screen.shows("Önizleme hazırlanıyor") {
                settle(&mut screen);
            }
            screen.state.editor.seek(100);
            let place = screen.bounds(TEXT).center();
            screen.frame(vec![egui::Event::PointerMoved(place)]);
            settle(&mut screen);
            save(&screen, "2-uzerine-gelince");
            screen.click_at(place);
            settle(&mut screen);
            save(&screen, "3-secili");
            let step = size.y / 40.0;
            for (way, name) in [
                (egui::vec2(1.0, 2.0 * step), "4-dikey-kilavuz"),
                (egui::vec2(step, -1.0), "5-yatay-kilavuz"),
                (egui::vec2(-step, -3.0 * step), "6-kilavuzsuz"),
            ] {
                let place = screen.bounds(TEXT).center();
                screen.hold(place, place + way);
                settle(&mut screen);
                save(&screen, name);
                screen.press(Key::Escape);
                screen.release(place + way);
            }
        }
    }

    /// The toolbar is drawn before the list that still holds the number.
    #[test]
    fn a_number_that_is_being_typed_gets_into_the_video() {
        let (exports, script) = export::tests::scripted();
        let mut controls =
            controls_with(ProjectConfig::default(), None, Templates::new(None, || {}));
        controls.exports = exports;
        let mut screen = Screen::with_width(MIN_WINDOW_SIZE.x, controls, |controls, ui| {
            controls.exports.update(ui.ctx());
            controls.toolbar(ui);
            controls.panel(ui);
            controls.begin_export(ui.ctx());
        });
        let old = screen.state.session.config().clone();
        screen.click("900");
        screen.frame(vec![egui::Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        screen.frame(vec![egui::Event::Text("1200".to_owned())]);
        assert_eq!(screen.state.session.config(), &old, "not meant yet");
        screen.click(export::NAME);
        let started = script.started.lock().unwrap();
        assert_eq!(started.len(), 1);
        assert_eq!(crate::settings::ball(&started[0]).gravity, 1200.0);
        assert_eq!(&started[0], screen.state.session.config());
    }

    #[test]
    fn the_toolbar_fits_into_the_smallest_window() {
        let templates = Templates::new(None, || {});
        let controls = controls_with(ProjectConfig::default(), None, templates);
        let width = MIN_WINDOW_SIZE.x - 2.0 * f32::from(theme::GAP);
        let screen = Screen::with_width(width, controls, |controls, ui| controls.toolbar(ui));
        let names = [
            "Rastgele",
            "Geri al",
            "Şablon kaydet",
            "Şablonlar",
            "Varsayılana dön",
            "Sıraya ekle",
            "Video üret",
        ];
        let buttons = names.map(|name| screen.bounds(name));
        for pair in buttons.windows(2) {
            assert!(pair[0].right() + 7.0 <= pair[1].left(), "{pair:?}");
            assert_eq!(pair[0].y_range(), pair[1].y_range());
        }
        assert_eq!(buttons[0].height(), theme::CONTROL_HEIGHT);
        assert_eq!(buttons[0].left(), 0.0);
        assert!((buttons[6].right() - width).abs() < 1.0, "{buttons:?}");
    }
}
