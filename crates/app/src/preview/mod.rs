//! The live preview: plays the game with the current settings and shows it inside the window.

mod clock;
mod follow;
mod player;
mod run;

use std::time::Duration;

use eframe::{
    egui::{self, Button, Key, Modifiers, RichText},
    wgpu,
};
use sekans_render::{FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, RenderError, SafeArea};

use crate::{settings::session::Session, theme};
use player::{Player, State};

const FRAME_SIZE: egui::Vec2 = egui::vec2(FRAME_WIDTH as f32, FRAME_HEIGHT as f32);
/// Wide enough for each of its names, so that the row does not move.
const PLAY_BUTTON_WIDTH: f32 = 84.0;

pub struct Preview {
    player: Player,
    /// Draws into the texture below, on the graphics device of the window.
    renderer: FrameRenderer,
    texture: egui::TextureId,
    shows_safe_area: bool,
    /// Made when it is needed for the first time.
    safe_area: Option<egui::TextureHandle>,
}

impl Preview {
    pub fn new(
        state: &eframe::egui_wgpu::RenderState,
        ctx: egui::Context,
    ) -> Result<Self, RenderError> {
        let renderer = FrameRenderer::new(state.device.clone(), state.queue.clone())?;
        let texture = state.renderer.write().register_native_texture(
            &state.device,
            renderer.display_view(),
            wgpu::FilterMode::Linear,
        );
        Ok(Self {
            player: Player::new(move || ctx.request_repaint()),
            renderer,
            texture,
            shows_safe_area: false,
            safe_area: None,
        })
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: &Session) {
        let now = ui.input(|input| input.time);
        self.player.update(session, now);

        let mut footer = egui::Frame::new();
        footer.inner_margin.top = theme::GAP / 2;
        egui::Panel::bottom("player")
            .resizable(false)
            .show_separator_line(false)
            .frame(footer)
            .show(ui, |ui| {
                controls(ui, &mut self.player, &mut self.shows_safe_area);
            });

        let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let frame = fit_frame(area);
        if self.player.take_redraw()
            && let Some(shown) = self.player.shown()
        {
            let follow = self.player.follow();
            self.renderer.set_texts(follow.texts());
            self.renderer
                .render(&shown.snapshot, self.player.effects(), follow.look());
        }
        if self.player.shown().is_some() {
            paint(ui, self.texture, frame);
        }
        if self.shows_safe_area {
            let layer = self
                .safe_area
                .get_or_insert_with(|| load_safe_area(ui.ctx()));
            paint(ui, layer.id(), frame);
        }

        // After the buttons, which may have changed what comes next.
        match self.player.wait(now) {
            Some(0.0) => ui.ctx().request_repaint(),
            Some(seconds) => ui
                .ctx()
                .request_repaint_after(Duration::from_secs_f64(seconds)),
            None => {}
        }
    }
}

fn paint(ui: &egui::Ui, texture: egui::TextureId, area: egui::Rect) {
    let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    ui.painter()
        .image(texture, area, whole, egui::Color32::WHITE);
}

/// Lies above the frame texture and is no part of it, so it cannot get into a video.
fn load_safe_area(ctx: &egui::Context) -> egui::TextureHandle {
    let size = [FRAME_WIDTH as usize, FRAME_HEIGHT as usize];
    let layer = SafeArea::STANDARD.layer();
    let image = egui::ColorImage::from_rgba_premultiplied(size, &layer);
    ctx.load_texture("safe area", image, egui::TextureOptions::LINEAR)
}

/// The rows below the picture.
fn controls(ui: &mut egui::Ui, player: &mut Player, shows_safe_area: &mut bool) {
    ui.horizontal_wrapped(|ui| {
        let (name, help) = match player.state() {
            State::Playing if player.can_play() => {
                ("Duraklat", "Önizlemeyi durdurur (boşluk tuşu).")
            }
            State::Paused => ("Oynat", "Kaldığı yerden sürdürür (boşluk tuşu)."),
            State::Playing | State::Finished | State::Failed => {
                ("Oynat", "Önizlemeyi yeniden oynatır (boşluk tuşu).")
            }
        };
        let size = egui::vec2(PLAY_BUTTON_WIDTH, 0.0);
        let play = ui
            .add_enabled(player.can_play(), Button::new(name).min_size(size))
            .on_hover_text(help);
        // With the keyboard on a button or in a text, the space bar belongs to that.
        let space = !ui.ctx().egui_wants_keyboard_input()
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space));
        if play.clicked() || space {
            player.toggle();
        }
        let restart = ui
            .add_enabled(player.can_play(), Button::new("Baştan"))
            .on_hover_text("Önizlemeyi ilk andan başlatır.");
        if restart.clicked() {
            player.restart();
        }
        ui.checkbox(shows_safe_area, "Güvenli alan").on_hover_text(
            "Paylaşım uygulamalarının düğme ve yazılarla kapattığı yerleri kırmızıyla gösterir; \
             videoda görünmez.",
        );
        if let Some(shown) = player.shown() {
            let seconds = shown.video_time as u32;
            let snapshot = &shown.snapshot;
            ui.label(format!(
                "{}:{:02}   {} / {} top",
                seconds / 60,
                seconds % 60,
                snapshot.count,
                snapshot.goal
            ))
            .on_hover_text("Geçen süre, şu anki top sayısı ve hedef.");
        }
    });
    let (note, is_problem) = note(player);
    let color = if is_problem {
        ui.visuals().warn_fg_color
    } else {
        ui.visuals().weak_text_color()
    };
    // Always there, so that the picture keeps its size.
    ui.label(RichText::new(note).color(color).small());
}

/// One line about the state of the preview, and whether it is about something unusual.
fn note(player: &Player) -> (&'static str, bool) {
    if player.follow().is_blocked() {
        return if player.can_play() {
            (
                "Önizleme önceki ayarları gösteriyor; soldaki turuncu yazılar düzelince yenilenir.",
                true,
            )
        } else {
            (
                "Önizleme için önce soldaki turuncu yazılarda anlatılan ayarları düzelt.",
                true,
            )
        };
    }
    match player.state() {
        State::Failed => ("Önizleme durdu. “Baştan” ile yeniden dene.", true),
        _ if player.is_behind() => (
            "Çok iş var, önizleme yavaşladı. Video normal hızda olacak.",
            true,
        ),
        State::Playing => ("Önizleme oynuyor.", false),
        State::Paused => ("Önizleme duraklatıldı.", false),
        State::Finished => ("Önizleme bitti.", false),
    }
}

/// Largest centered rectangle inside `area` with the frame's aspect ratio.
fn fit_frame(area: egui::Rect) -> egui::Rect {
    let scale = (area.size() / FRAME_SIZE).min_elem();
    egui::Rect::from_center_size(area.center(), FRAME_SIZE * scale)
}

#[cfg(test)]
mod tests {
    use sekans_config::ProjectConfig;

    use super::*;
    use crate::{screen::Screen, settings::ball_mut};

    #[test]
    fn frame_keeps_its_aspect_ratio_in_any_area() {
        for size in [[1280.0, 800.0], [300.0, 1500.0], [900.0, 1600.0]] {
            let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), size.into());
            let frame = fit_frame(area);
            assert!((frame.aspect_ratio() - 9.0 / 16.0).abs() < 1e-4, "{size:?}");
            assert!(area.expand(0.01).contains_rect(frame), "{size:?}");
            assert!((frame.center() - area.center()).length() < 0.01, "{size:?}");
            let fills_one_side = (frame.width() - area.width()).abs() < 0.01
                || (frame.height() - area.height()).abs() < 0.01;
            assert!(fills_one_side, "{size:?}");
        }
    }

    struct Stage {
        session: Session,
        player: Player,
        shows_safe_area: bool,
        text: String,
    }

    fn stage(config: ProjectConfig) -> Screen<Stage> {
        let stage = Stage {
            session: Session::new(config),
            player: Player::new(|| {}),
            shows_safe_area: false,
            text: String::new(),
        };
        Screen::new(stage, |stage, ui| {
            let now = ui.input(|input| input.time);
            stage.player.update(&stage.session, now);
            controls(ui, &mut stage.player, &mut stage.shows_safe_area);
            ui.text_edit_singleline(&mut stage.text)
                .labelled_by(ui.label("Yazı").id);
        })
    }

    #[test]
    fn buttons_and_the_space_bar_control_the_player() {
        let mut screen = stage(ProjectConfig::default());
        while screen.state.player.shown().is_none() {
            std::thread::sleep(Duration::from_millis(5));
            screen.frame(vec![]);
        }
        screen.click("Duraklat");
        assert_eq!(screen.state.player.state(), State::Paused);
        assert!(screen.shows("Önizleme duraklatıldı."));
        screen.press(Key::Space);
        assert_eq!(screen.state.player.state(), State::Playing);
        screen.press(Key::Space);
        assert_eq!(screen.state.player.state(), State::Paused);

        screen.click("Güvenli alan");
        assert!(screen.state.shows_safe_area);
        screen.click("Baştan");
        assert_eq!(screen.state.player.state(), State::Playing);

        // In a text the space bar writes a space.
        let field = screen.center_of_text_field();
        screen.click_at(field);
        screen.frame(vec![egui::Event::Text(" ".to_owned())]);
        screen.press(Key::Space);
        assert_eq!(screen.state.text, " ");
        assert_eq!(screen.state.player.state(), State::Playing);
    }

    #[test]
    fn the_note_tells_why_the_preview_does_not_follow() {
        let mut broken = ProjectConfig::default();
        ball_mut(&mut broken).ball_radius = 18.0;
        let screen = stage(broken);
        assert!(screen.is_disabled("Oynat") && screen.is_disabled("Baştan"));
        assert!(note(&screen.state.player).0.contains("düzelt"));

        let mut screen = stage(ProjectConfig::default());
        let mut config = ProjectConfig::default();
        ball_mut(&mut config).ball_radius = 18.0;
        screen.state.session.replace(config);
        screen.frame(vec![]);
        assert!(note(&screen.state.player).0.contains("önceki ayarları"));
    }
}
