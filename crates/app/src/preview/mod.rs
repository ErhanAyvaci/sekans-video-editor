//! Shows the offscreen frame inside the window.

use eframe::{egui, wgpu};
use sekans_config::Look;
use sekans_render::{Effects, FRAME_HEIGHT, FRAME_WIDTH, FrameRenderer, RenderError};
use sekans_sim::{Ball, Blades, Snapshot};

const FRAME_SIZE: egui::Vec2 = egui::vec2(FRAME_WIDTH as f32, FRAME_HEIGHT as f32);

/// The rendered frame, registered as an egui texture on the same graphics device.
pub struct Preview {
    /// Owns the frame texture and will draw the following frames.
    _renderer: FrameRenderer,
    texture: egui::TextureId,
}

impl Preview {
    /// Renders a sample frame once; live frames follow with the simulation.
    pub fn new(state: &eframe::egui_wgpu::RenderState) -> Result<Self, RenderError> {
        let mut renderer = FrameRenderer::new(state.device.clone(), state.queue.clone())?;
        renderer.render(&sample(), &Effects::new(0), Look::Neon);
        let texture = state.renderer.write().register_native_texture(
            &state.device,
            renderer.display_view(),
            wgpu::FilterMode::Linear,
        );
        Ok(Self {
            _renderer: renderer,
            texture,
        })
    }

    /// Paints the frame as large as the available space allows.
    pub fn show(&self, ui: &mut egui::Ui) {
        let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        ui.painter().image(
            self.texture,
            fit_frame(area),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
}

/// A hand-made moment of a game, until the preview plays the simulation.
fn sample() -> Snapshot {
    let centers = [
        [330.0, 620.0],
        [610.0, 560.0],
        [790.0, 830.0],
        [420.0, 1010.0],
        [640.0, 1090.0],
        [270.0, 860.0],
    ];
    Snapshot {
        ball_radius: 18.0,
        balls: (0..)
            .zip(centers)
            .map(|(generation, center)| Ball::new(center, generation))
            .collect(),
        blades: Blades {
            count: 6,
            angle: 0.26,
            length: 290.0,
            thickness: 16.0,
            hub_radius: 28.0,
        },
        ..Snapshot::default()
    }
}

/// Largest centered rectangle inside `area` with the frame's aspect ratio.
fn fit_frame(area: egui::Rect) -> egui::Rect {
    let scale = (area.size() / FRAME_SIZE).min_elem();
    egui::Rect::from_center_size(area.center(), FRAME_SIZE * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
