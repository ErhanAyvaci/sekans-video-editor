//! The marks above the tracks.

use eframe::egui::{self, Rect, Stroke, TextStyle};

use super::view::View;
use crate::editor::time;

/// Frames between two marks that people find easy to count.
const STEPS: [u64; 15] = [
    1, 5, 10, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 18_000, 36_000, 216_000,
];
/// Points between two times, and between two marks.
const TIME_SPACE: f32 = 64.0;
const MARK_SPACE: f32 = 8.0;

/// Frames between two times and between two marks.
fn steps(scale: f32) -> (u64, u64) {
    let is_wide = |step: u64, space: f32| step as f32 * scale >= space;
    let time = STEPS.into_iter().find(|step| is_wide(*step, TIME_SPACE));
    let time = time.unwrap_or_else(|| (TIME_SPACE / scale) as u64);
    let mark = STEPS
        .into_iter()
        .find(|step| is_wide(*step, MARK_SPACE) && time.is_multiple_of(*step));
    (time, mark.unwrap_or(time))
}

pub fn paint(ui: &egui::Ui, area: Rect, view: &View) {
    let painter = ui.painter().with_clip_rect(area);
    let color = ui.visuals().weak_text_color();
    let font = TextStyle::Small.resolve(ui.style());
    let (time_step, mark_step) = steps(view.scale());
    let last = view.frame(area.width()) as u64;
    let first = (view.first() as u64).saturating_sub(time_step) / mark_step * mark_step;
    for frame in (first..=last).step_by(mark_step as usize) {
        let x = area.left() + view.x(frame as f64);
        let has_time = frame.is_multiple_of(time_step);
        let height = if has_time { area.height() } else { 4.0 };
        painter.vline(
            x,
            area.bottom() - height..=area.bottom(),
            Stroke::new(1.0, color.gamma_multiply(0.5)),
        );
        if has_time {
            let text = if time_step.is_multiple_of(60) {
                time::format_seconds(frame)
            } else {
                time::format(frame)
            };
            let place = egui::pos2(x + 8.0, area.top());
            painter.text(place, egui::Align2::LEFT_TOP, text, font.clone(), color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_never_run_into_each_other() {
        let mut scale = 0.0001;
        while scale <= 20.0 {
            let (time, mark) = steps(scale);
            assert!(time as f32 * scale >= TIME_SPACE - 1.0, "{scale}");
            assert!(time < 220_000 || scale < 0.001, "{scale}");
            assert!(mark > 0 && time.is_multiple_of(mark), "{scale}");
            scale *= 1.3;
        }
    }
}
