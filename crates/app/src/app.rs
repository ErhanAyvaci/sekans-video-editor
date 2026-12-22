//! The main window: buttons above, settings on the left, preview on the right, status below.

use std::{error::Error, time::Duration};

use eframe::egui::{self, Key, Modifiers, RichText};

use crate::{
    export::{self, Exports, News},
    panel::{self, Panel},
    preview::Preview,
    settings::{
        random::{self, Rng},
        session::Session,
        store::{self, SaveState, Saver},
    },
    templates::{Event, Templates},
    theme, trial,
};

pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);
/// Fits a 1080p screen at 200 %: 960x540 points, minus the title bar and the taskbar.
pub const MIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(720.0, 430.0);
/// Height of the title bar and the taskbar of Windows, in points.
const SYSTEM_BARS: f32 = 84.0;

const PANEL_WIDTH: f32 = 400.0;
/// Extra space between buttons that do not belong together.
const BUTTON_GROUP_GAP: f32 = 12.0;
/// Folder of the templates, inside the one of the settings.
const TEMPLATES: &str = "sablonlar";
/// Settings are written once nothing changed for this long.
const SAVE_PAUSE: Duration = Duration::from_millis(500);

pub struct StudioApp {
    preview: Preview,
    controls: Controls,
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
        let mut app = Self {
            preview: Preview::new(state, cc.egui_ctx.clone())?,
            controls: Controls::new(config, rng, notice, templates, exports),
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
        for news in self.controls.exports.take_news() {
            match news {
                News::Opened => self.preview.pause(),
                News::Say(message) => self.controls.say(message),
            }
        }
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
            self.preview.toggle();
        }

        let gap = theme::GAP;
        let card = egui::Frame::new()
            .corner_radius(theme::CARD_RADIUS)
            .inner_margin(gap);
        let backdrop = egui::Frame::new().fill(theme::BACKDROP).inner_margin(gap);
        let saving = self.saver.as_mut().map(|saver| saver.state().clone());

        egui::CentralPanel::default()
            .frame(backdrop)
            .show(ui, |ui| {
                let mut above = egui::Frame::new();
                above.inner_margin.bottom = gap * 3 / 4;
                egui::Panel::top("toolbar")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(above)
                    .show(ui, |ui| self.controls.toolbar(ui));

                if self.controls.exports.has_strip() {
                    let mut strip = card.fill(theme::GROUND);
                    strip.inner_margin.top = gap / 2;
                    strip.inner_margin.bottom = gap / 2;
                    strip.outer_margin.bottom = gap * 3 / 4;
                    egui::Panel::top("export")
                        .resizable(false)
                        .show_separator_line(false)
                        .frame(strip)
                        .show(ui, |ui| self.controls.export_strip(ui));
                }

                let mut below = egui::Frame::new();
                below.inner_margin.top = gap / 2;
                egui::Panel::bottom("status")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(below)
                    .show(ui, |ui| self.controls.status_line(ui, saving.as_ref()));

                // The list scrolls all the way to the lower edge.
                let mut list = card.fill(theme::GROUND);
                list.inner_margin.top = gap * 3 / 4;
                list.inner_margin.bottom = 0;
                list.inner_margin.left -= panel::TITLE_PADDING as i8;
                list.inner_margin.right -= panel::TITLE_PADDING as i8;
                egui::Panel::left("settings")
                    .resizable(false)
                    .show_separator_line(false)
                    .exact_size(PANEL_WIDTH)
                    .frame(list)
                    .show(ui, |ui| {
                        panel::scrolling(ui, |ui| self.controls.panel(ui));
                    });

                let mut stage = card.fill(theme::STAGE).inner_margin(gap / 2);
                stage.outer_margin.left = gap;
                egui::CentralPanel::default().frame(stage).show(ui, |ui| {
                    self.preview.show(ui, &self.controls.session);
                });
            });

        self.controls.dialogs(ui.ctx());
        self.controls.begin_export(ui.ctx());

        if self.controls.session.revision() != self.saved_revision {
            self.save();
        }
    }

    fn on_exit(&mut self) {
        if let Some(saver) = &mut self.saver {
            saver.finish();
        }
    }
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
        if let Some(notice) = &self.notice {
            let color = ui.visuals().warn_fg_color;
            let read = egui::Frame::new()
                .stroke(egui::Stroke::new(1.0, color))
                .corner_radius(8)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(notice).color(color));
                    ui.button("Tamam").clicked()
                });
            ui.add_space(6.0);
            if read.inner {
                self.notice = None;
            }
        }
        self.panel.show(ui, &mut self.session, &mut self.rng);
    }

    /// The main action is on the right, everything else on the left.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let main = theme::button_width(ui, export::NAME);
            let others = ui.available_width() - main - spacing;
            // A second row rather than running into the main button.
            ui.allocate_ui(egui::vec2(others, theme::CONTROL_HEIGHT), |ui| {
                ui.horizontal_wrapped(|ui| self.other_actions(ui));
            });
            let right = egui::Layout::right_to_left(egui::Align::Min);
            ui.with_layout(right, |ui| {
                self.exports.button(ui, self.session.errors().is_empty());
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

    fn export_strip(&mut self, ui: &mut egui::Ui) {
        self.exports.strip(ui, &self.session);
    }

    /// Call it when everything had the chance to change the settings.
    fn begin_export(&mut self, ctx: &egui::Context) {
        self.exports.begin(ctx, &self.session);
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
    use sekans_config::ProjectConfig;

    use super::*;
    use crate::{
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
            "Video üret",
        ];
        let buttons = names.map(|name| screen.bounds(name));
        for pair in buttons.windows(2) {
            assert!(pair[0].right() + 7.0 <= pair[1].left(), "{pair:?}");
            assert_eq!(pair[0].y_range(), pair[1].y_range());
        }
        assert_eq!(buttons[0].height(), theme::CONTROL_HEIGHT);
        assert_eq!(buttons[0].left(), 0.0);
        assert!((buttons[5].right() - width).abs() < 1.0, "{buttons:?}");
    }
}
