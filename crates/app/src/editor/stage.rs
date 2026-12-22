//! The picture above the timeline.

use eframe::egui::{
    self, Color32, FontId, Rect, StrokeKind, TextStyle as Font, pos2, text::LayoutJob,
};
use sekans_project::{Project, TextStyle};
use sekans_render::FRAME_WIDTH;

use super::{time, timeline::clip_name};
use crate::{fonts, theme};

/// Draws one frame of the video.
pub trait Stage {
    /// `frame` is one of the video, so there is always a clip. `area` is 9:16. Must not wait for
    /// anything: what is not ready yet is drawn later, after a repaint was asked for.
    fn paint(&mut self, ui: &mut egui::Ui, project: &Project, frame: u64, area: Rect);
}

/// Only tells which clip would be seen, with the texts about where they will be.
pub struct Placeholder;

impl Stage for Placeholder {
    fn paint(&mut self, ui: &mut egui::Ui, project: &Project, frame: u64, area: Rect) {
        let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let visuals = ui.visuals();
        let outline = visuals.widgets.noninteractive.bg_stroke;
        painter.rect(area, 0.0, theme::GROUND, outline, StrokeKind::Inside);
        if let Some(at) = project.clip_at(frame) {
            let text = format!(
                "{}\n{}",
                clip_name(at.clip),
                time::format(at.source_frame.into())
            );
            let font = Font::Small.resolve(ui.style());
            let color = visuals.weak_text_color();
            let mut job = LayoutJob::simple(text, font, color, area.width() - 8.0);
            job.halign = egui::Align::Center;
            let text = painter.layout_job(job);
            let top = area.center().y - text.size().y / 2.0;
            painter.galley(pos2(area.center().x, top), text, color);
        }
        let scale = area.width() / FRAME_WIDTH as f32;
        for (text, _) in project.texts_at(frame) {
            let family = match text.style {
                TextStyle::Plain => egui::FontFamily::Proportional,
                _ => fonts::semibold(),
            };
            let font = FontId::new(text.size * scale, family);
            let mut job = LayoutJob::simple(text.text.clone(), font, Color32::WHITE, area.width());
            job.halign = egui::Align::Center;
            let shown = painter.layout_job(job);
            let center = area.min + egui::vec2(text.center.x, text.center.y) * scale;
            let place = pos2(center.x, center.y - shown.size().y / 2.0);
            painter.galley(place, shown, Color32::WHITE);
        }
    }
}
