//! The main window: settings on the left, preview on the right, buttons and status below.

use std::{error::Error, time::Duration};

use eframe::egui::{self, RichText};

use crate::{
    brand::Logo,
    panel::Panel,
    preview::Preview,
    settings::{
        random::{self, Rng},
        session::Session,
        store::{self, SaveState, Saver},
    },
    theme,
};

pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);
/// Fits a 1080p screen at 200 %: 960x540 points, minus the title bar and the taskbar.
pub const MIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(720.0, 430.0);
/// Height of the title bar and the taskbar of Windows, in points.
const SYSTEM_BARS: f32 = 84.0;

const LOGO_WIDTH: f32 = 160.0;
const PANEL_WIDTH: f32 = 400.0;
/// Settings are written once nothing changed for this long.
const SAVE_PAUSE: Duration = Duration::from_millis(500);

pub struct StudioApp {
    logo: Logo,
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
        let (config, notice, saver) = match store::user_folder() {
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
            logo: Logo::new()?,
            preview: Preview::new(state)?,
            controls: Controls::new(config, rng, notice),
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.size_checked {
            let monitor = ui.input(|input| input.viewport().monitor_size);
            if let Some(monitor) = monitor {
                self.size_checked = true;
                if !window_fits(monitor) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                }
            }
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
                let mut footer = egui::Frame::new();
                footer.inner_margin.top = gap / 2;
                egui::Panel::bottom("actions")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(footer)
                    .show(ui, |ui| self.controls.footer(ui, saving.as_ref()));

                egui::Panel::left("settings")
                    .resizable(false)
                    .show_separator_line(false)
                    .exact_size(PANEL_WIDTH)
                    .frame(card.fill(theme::GROUND))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                self.logo.show(ui, LOGO_WIDTH);
                                ui.add_space(6.0);
                                self.controls.panel(ui);
                            });
                    });

                let mut stage = card.fill(theme::STAGE).inner_margin(gap / 2);
                stage.outer_margin.left = gap;
                egui::CentralPanel::default().frame(stage).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Örnek görüntü: ayarlar henüz buraya yansımıyor.")
                                .weak()
                                .small(),
                        );
                    });
                    self.preview.show(ui);
                });
            });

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
    message: Option<(u64, &'static str)>,
}

impl Controls {
    fn new(config: sekans_config::ProjectConfig, rng: Rng, notice: Option<String>) -> Self {
        Self {
            session: Session::new(config),
            panel: Panel::new(),
            rng,
            notice,
            message: None,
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

    fn footer(&mut self, ui: &mut egui::Ui, saving: Option<&SaveState>) {
        ui.horizontal_wrapped(|ui| {
            not_ready(
                ui,
                "Önizle",
                "Henüz hazır değil: canlı önizleme sonraki sürümde.",
            );
            let shuffle = ui.button("Rastgele").on_hover_text(
                "Yeni bir şans numarası ve güzel sonuç veren oyun ayarları seçer; yazılar, ses \
                 ve görünüm değişmez.",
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
            let reset = ui
                .button("Varsayılana dön")
                .on_hover_text("Yazılar ve ses dahil bütün ayarları baştaki hâline getirir.");
            if reset.clicked() {
                self.session.replace(random::fresh(&mut self.rng));
                self.say("Varsayılan ayarlara dönüldü. “Geri al” öncekine döndürür.");
            }
            not_ready(
                ui,
                "Şablon Kaydet",
                "Henüz hazır değil: şablonlar sonraki sürümlerde.",
            );
            not_ready(
                ui,
                "VİDEO ÜRET",
                "Henüz hazır değil: video üretimi sonraki sürümlerde.",
            );
        });
        let (text, color) = self.status(ui.visuals(), saving);
        ui.label(RichText::new(text).color(color).small());
    }

    /// Remembers a message until the next change.
    fn say(&mut self, message: &'static str) {
        self.message = Some((self.session.revision(), message));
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
                "Bazı ayarlar birbirine uymuyor; soldaki turuncu yazılara bak. Değişikliklerin \
                 saklanıyor."
                    .to_owned(),
                visuals.error_fg_color,
            ),
            (Some(state), 0) => match (self.message, state) {
                (Some((revision, message)), _) if revision == self.session.revision() => {
                    (message.to_owned(), calm)
                }
                (_, SaveState::Saving) => ("Ayarlar kaydediliyor...".to_owned(), calm),
                _ => ("Ayarlar kaydedildi.".to_owned(), calm),
            },
        }
    }
}

/// A button for something that does not exist yet.
fn not_ready(ui: &mut egui::Ui, name: &str, reason: &str) {
    ui.add_enabled(false, egui::Button::new(name))
        .on_disabled_hover_text(reason);
}

#[cfg(test)]
mod tests {
    use sekans_config::ProjectConfig;

    use super::*;
    use crate::{screen::Screen, settings::ball_mut};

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
        let new = |config| Controls::new(config, Rng::new(1), None);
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
        let controls = Controls::new(start.clone(), Rng::new(1), Some("Bilgi".to_owned()));
        let mut screen = Screen::new(controls, |controls, ui| {
            controls.panel(ui);
            controls.footer(ui, Some(&SaveState::Saved));
        });
        assert!(screen.is_disabled("Geri al"));
        for name in ["Önizle", "Şablon Kaydet", "VİDEO ÜRET"] {
            assert!(screen.is_disabled(name), "{name}");
            screen.click(name);
        }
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
}
