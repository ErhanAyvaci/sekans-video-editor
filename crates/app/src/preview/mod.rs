//! The live preview: plays the game with the current settings and shows it inside the window.

pub mod clock;
mod follow;
mod player;
mod run;

use std::time::Duration;

use eframe::{
    egui::{self, Button, RichText, TextStyle},
    wgpu,
};
use sekans_render::{FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, RenderError, SafeArea};

use crate::{settings::session::Session, sound::Sound, theme};
use player::{Player, State};

const FRAME_SIZE: egui::Vec2 = egui::vec2(FRAME_WIDTH as f32, FRAME_HEIGHT as f32);
/// Wide enough for each of its names, so that the row does not move.
const PLAY_BUTTON_WIDTH: f32 = 84.0;
/// Space between the play buttons and the switches when they share a line.
const GROUP_GAP: f32 = 20.0;
/// Longest line of a message in the middle of the stage.
const MESSAGE_WIDTH: f32 = 320.0;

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
        let waker = ctx.clone();
        let sound = Sound::new(move || waker.request_repaint());
        Ok(Self {
            player: Player::new(sound, move || ctx.request_repaint()),
            renderer,
            texture,
            shows_safe_area: false,
            safe_area: None,
        })
    }

    /// Plays or pauses.
    pub fn toggle(&mut self) {
        self.player.toggle();
    }

    /// Makes room for something else that is to be watched and heard.
    pub fn pause(&mut self) {
        self.player.pause();
    }

    /// Pauses while something else takes the place of the preview, so nobody calls
    /// [`show`](Self::show).
    pub fn leave(&mut self) {
        self.player.pause();
        self.player.speak();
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
        } else if let Some(message) = message(&self.player) {
            show_message(ui, area, message);
        }
        if self.shows_safe_area && self.player.shown().is_some() {
            let layer = self
                .safe_area
                .get_or_insert_with(|| load_safe_area(ui.ctx()));
            paint(ui, layer.id(), frame);
        }

        // After the buttons, which may have changed what comes next.
        self.player.speak();
        match self.player.wait(now) {
            Some(0.0) => ui.ctx().request_repaint(),
            Some(seconds) => ui
                .ctx()
                .request_repaint_after(Duration::from_secs_f64(seconds)),
            None => {}
        }
    }
}

/// Shows the whole texture.
pub fn paint(ui: &egui::Ui, texture: egui::TextureId, area: egui::Rect) {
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

/// Why there is no picture, and what helps: a title and a sentence.
fn message(player: &Player) -> Option<(&'static str, &'static str)> {
    if player.shown().is_some() {
        None
    } else if player.follow().is_blocked() {
        Some((
            "Önizleme için bir ayar düzeltilmeli",
            "Soldaki “düzeltilmeli” yazan bölüme bak. Ayar düzelince önizleme kendiliğinden \
             başlar.",
        ))
    } else if player.state() == State::Failed {
        Some(("Önizleme durdu", "“Baştan” ile yeniden dene."))
    } else {
        None
    }
}

/// Shows the message in the middle of `area`.
fn show_message(ui: &mut egui::Ui, area: egui::Rect, (title, text): (&str, &str)) {
    let width = area.width().min(MESSAGE_WIDTH);
    let visuals = ui.visuals();
    let parts = [
        (title, TextStyle::Heading, visuals.text_color()),
        (text, TextStyle::Body, visuals.weak_text_color()),
    ]
    .map(|(text, style, color)| {
        let font = style.resolve(ui.style());
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
        job.halign = egui::Align::Center;
        ui.painter().layout_job(job)
    });
    let gap = ui.spacing().item_spacing.y;
    let height = parts[0].size().y + gap + parts[1].size().y;
    let mut top = area.center().y - height / 2.0;
    for part in parts {
        let size = egui::vec2(width, part.size().y);
        let place = egui::Rect::from_min_size(egui::pos2(area.center().x - width / 2.0, top), size);
        ui.put(place, egui::Label::new(part));
        top += size.y + gap;
    }
}

/// The rows below the picture.
fn controls(ui: &mut egui::Ui, player: &mut Player, shows_safe_area: &mut bool) {
    centered_groups(ui, |ui, group| match group {
        Group::Playing => play_buttons(ui, player),
        Group::Switches => switches(ui, player, shows_safe_area),
    });
    state_line(ui, player);
}

#[derive(Clone, Copy)]
enum Group {
    Playing,
    Switches,
}

/// Two groups of controls in the middle: in one line, or below each other when that is too long.
fn centered_groups(ui: &mut egui::Ui, mut show: impl FnMut(&mut egui::Ui, Group)) {
    // Only known once they were drawn.
    let id = ui.scope_id().with("group widths");
    let known: [f32; 2] = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let mut widths = [0.0; 2];
    let available = ui.available_width();
    let mut show = |ui: &mut egui::Ui, group: Group| {
        let shown = ui.horizontal(|ui| show(ui, group));
        widths[group as usize] = shown.response.rect.width();
    };

    let gap = GROUP_GAP - ui.spacing().item_spacing.x;
    let together = known[0] + GROUP_GAP + known[1];
    if together <= available {
        ui.horizontal(|ui| {
            ui.add_space((available - together) / 2.0);
            show(ui, Group::Playing);
            ui.add_space(gap);
            show(ui, Group::Switches);
        });
    } else {
        for group in [Group::Playing, Group::Switches] {
            ui.horizontal(|ui| {
                ui.add_space(((available - known[group as usize]) / 2.0).max(0.0));
                show(ui, group);
            });
        }
    }

    if (0..2).any(|group| (widths[group] - known[group]).abs() > 0.5) {
        ui.data_mut(|data| data.insert_temp(id, widths));
        // Draws again before anyone sees it in the wrong place.
        ui.ctx().request_discard("centering the play buttons");
    }
}

fn play_buttons(ui: &mut egui::Ui, player: &mut Player) {
    let (name, help) = match player.state() {
        State::Playing if player.can_play() => ("Duraklat", "Önizlemeyi durdurur (boşluk tuşu)."),
        State::Paused => ("Oynat", "Kaldığı yerden sürdürür (boşluk tuşu)."),
        State::Playing | State::Finished | State::Failed => {
            ("Oynat", "Önizlemeyi yeniden oynatır (boşluk tuşu).")
        }
    };
    let size = egui::vec2(PLAY_BUTTON_WIDTH, 0.0);
    let play = ui
        .add_enabled(player.can_play(), Button::new(name).min_size(size))
        .on_hover_text(help);
    if play.clicked() {
        player.toggle();
    }
    let restart = ui
        .add_enabled(player.can_play(), Button::new("Baştan"))
        .on_hover_text("Önizlemeyi ilk andan başlatır.");
    if restart.clicked() {
        player.restart();
    }
}

fn switches(ui: &mut egui::Ui, player: &mut Player, shows_safe_area: &mut bool) {
    let mut is_on = player.sound().is_on();
    let sound = theme::switch(ui, &mut is_on, "Önizleme sesi").on_hover_text(
        "Yalnızca burada duyduğun sesi açar veya kapatır; üretilecek videonun sesi değişmez. \
         Videonun ses düzeyi soldaki “Ses” bölümündedir.",
    );
    if sound.changed() {
        player.sound().turn(is_on);
    }
    ui.add_space(4.0);
    theme::switch(ui, shows_safe_area, "Güvenli alan").on_hover_text(
        "Paylaşım uygulamalarının düğme ve yazılarla kapattığı yerleri kırmızıyla gösterir; \
         videoda görünmez.",
    );
}

/// Time and number of balls, and what the preview is doing.
fn state_line(ui: &mut egui::Ui, player: &mut Player) {
    // Already in the middle of the stage. The line stays, so that nothing moves.
    let (note, is_problem) = match message(player) {
        Some(_) => (" ", false),
        None => note(player),
    };
    let color = if is_problem {
        ui.visuals().warn_fg_color
    } else {
        ui.visuals().weak_text_color()
    };
    let font = TextStyle::Small.resolve(ui.style());
    let width = |text: &str| {
        let text = text.to_owned();
        let text = ui.painter().layout_no_wrap(text, font.clone(), color);
        text.size().x
    };
    let progress = player.shown().map(|shown| {
        let seconds = shown.video_time as u32;
        let snapshot = &shown.snapshot;
        format!(
            "{}:{:02}   {} / {} top",
            seconds / 60,
            seconds % 60,
            snapshot.count,
            snapshot.goal
        )
    });
    let note_width = width(note);
    let note = RichText::new(note).color(color).small();
    let Some(progress) = progress else {
        ui.vertical_centered(|ui| ui.label(note));
        return;
    };

    let total = width(&progress) + GROUP_GAP + note_width;
    let progress = RichText::new(progress).small();
    let help = "Geçen süre, şu anki top sayısı ve hedef.";
    let free = ui.available_width() - total;
    if free >= 0.0 {
        let gap = GROUP_GAP - ui.spacing().item_spacing.x;
        // No higher than the text.
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal(|ui| {
            ui.add_space(free / 2.0);
            ui.label(progress).on_hover_text(help);
            ui.add_space(gap);
            ui.label(note);
        });
    } else {
        ui.vertical_centered(|ui| {
            ui.label(progress).on_hover_text(help);
            ui.label(note);
        });
    }
}

/// One line about the state of the preview, and whether it is about something unusual.
fn note(player: &mut Player) -> (&'static str, bool) {
    if player.follow().is_blocked() {
        return if player.can_play() {
            (
                "Önizleme önceki ayarları gösteriyor; soldaki “düzeltilmeli” yazan bölüm düzelince \
                 yenilenir.",
                true,
            )
        } else {
            (
                "Önizleme için önce soldaki “düzeltilmeli” yazan bölümdeki ayarları düzelt.",
                true,
            )
        };
    }
    match player.state() {
        State::Failed => ("Önizleme durdu. “Baştan” ile yeniden dene.", true),
        _ if player.is_behind() => ("Önizleme yavaşladı; video normal olacak.", true),
        _ if player.sound().is_missing() => (
            "Ses çıkışı bulunamadı; önizleme sessiz. Hoparlör veya kulaklık takılınca ses gelir.",
            true,
        ),
        State::Playing => ("Önizleme oynuyor.", false),
        State::Paused => ("Önizleme duraklatıldı.", false),
        State::Finished => ("Önizleme bitti.", false),
    }
}

/// Largest centered rectangle inside `area` with the frame's aspect ratio.
pub fn fit_frame(area: egui::Rect) -> egui::Rect {
    let scale = (area.size() / FRAME_SIZE).min_elem();
    egui::Rect::from_center_size(area.center(), FRAME_SIZE * scale)
}

#[cfg(test)]
mod tests {
    use sekans_config::ProjectConfig;

    use super::*;
    use eframe::egui::Key;

    use crate::{app::take_space, screen::Screen, settings::ball_mut};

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
        stage_with_width(360.0, config)
    }

    fn stage_with_width(width: f32, config: ProjectConfig) -> Screen<Stage> {
        let stage = Stage {
            session: Session::new(config),
            player: Player::new(Sound::silent(), || {}),
            shows_safe_area: false,
            text: String::new(),
        };
        Screen::with_width(width, stage, |stage, ui| {
            if take_space(ui) {
                stage.player.toggle();
            }
            let now = ui.input(|input| input.time);
            stage.player.update(&stage.session, now);
            if let Some(message) = message(&stage.player) {
                let (area, _) =
                    ui.allocate_exact_size(egui::vec2(300.0, 300.0), egui::Sense::hover());
                show_message(ui, area, message);
            }
            controls(ui, &mut stage.player, &mut stage.shows_safe_area);
            stage.player.speak();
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
        screen.click("Önizleme sesi");
        assert!(!screen.state.player.sound().is_on());
        assert_eq!(screen.state.session.config(), &ProjectConfig::default());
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
        let mut screen = stage(broken);
        assert!(screen.is_disabled("Oynat") && screen.is_disabled("Baştan"));
        assert!(note(&mut screen.state.player).0.contains("düzelt"));
        // It stands where the picture would be, and only there.
        assert!(screen.shows("Önizleme için bir ayar düzeltilmeli"));
        let below = note(&mut screen.state.player).0;
        assert!(!screen.shows(below));

        let mut screen = stage(ProjectConfig::default());
        let mut config = ProjectConfig::default();
        ball_mut(&mut config).ball_radius = 18.0;
        screen.state.session.replace(config);
        screen.frame(vec![]);
        assert!(note(&mut screen.state.player).0.contains("önceki ayarları"));
    }

    #[test]
    fn the_controls_are_in_the_middle_at_any_width() {
        for (width, lines) in [(800.0, 1), (252.0, 2)] {
            let mut screen = stage_with_width(width, ProjectConfig::default());
            screen.frame(vec![]);
            let [play, restart, sound, safe] =
                ["Duraklat", "Baştan", "Önizleme sesi", "Güvenli alan"]
                    .map(|name| screen.bounds(name));
            let ends = if lines == 1 {
                vec![(play, safe)]
            } else {
                vec![(play, restart), (sound, safe)]
            };
            for (first, last) in ends {
                let middle = (first.left() + last.right()) / 2.0;
                assert!((middle - width / 2.0).abs() < 1.0, "{width}: {middle}");
            }
            assert_eq!(play.top() == sound.top(), lines == 1);
        }
    }
}
