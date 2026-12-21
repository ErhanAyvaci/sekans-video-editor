//! Product name, window icon and logo. The images are compiled into the program.

use eframe::{
    egui::{self, emath::GuiRounding as _},
    icon_data,
};
use image::{ImageError, ImageFormat, Rgba, RgbaImage, imageops};

pub const NAME: &str = "Sekans";

const ICON_PNG: &[u8] = include_bytes!("../../../assets/brand/sekans-icon.png");
const LOGO_PNG: &[u8] = include_bytes!("../../../assets/brand/sekans-logo-koyu-zemin.png");

/// Icon for the title bar and the taskbar.
pub fn icon() -> Result<egui::IconData, ImageError> {
    icon_data::from_png_bytes(ICON_PNG)
}

/// The logo for dark backgrounds.
///
/// It is scaled down to the exact number of screen pixels it covers. Leaving that to the
/// graphics card would skip most of the source pixels and give jagged edges.
pub struct Logo {
    /// Premultiplied alpha, so that transparent pixels do not darken the edges.
    source: RgbaImage,
    texture: Option<egui::TextureHandle>,
}

impl Logo {
    pub fn new() -> Result<Self, ImageError> {
        let mut source =
            image::load_from_memory_with_format(LOGO_PNG, ImageFormat::Png)?.to_rgba8();
        for Rgba(pixel) in source.pixels_mut() {
            let [r, g, b, a] = *pixel;
            *pixel = egui::Color32::from_rgba_unmultiplied(r, g, b, a).to_array();
        }
        Ok(Self {
            source,
            texture: None,
        })
    }

    /// Shows the logo `width` points wide.
    pub fn show(&mut self, ui: &mut egui::Ui, width: f32) {
        let pixels_per_point = ui.pixels_per_point();
        let pixels = self.pixel_size(width * pixels_per_point);
        let size = egui::vec2(pixels[0] as f32, pixels[1] as f32) / pixels_per_point;
        let (area, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, NAME));

        // Only runs again when the window moves to a screen with another scale.
        let texture = match self.texture.take() {
            Some(texture) if texture.resolution() == pixels => texture,
            _ => ui
                .ctx()
                .load_texture("logo", self.scaled(pixels), egui::TextureOptions::LINEAR),
        };
        ui.painter().image(
            texture.id(),
            egui::Rect::from_min_size(area.min.round_to_pixels(pixels_per_point), size),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        self.texture = Some(texture);
    }

    /// Whole-pixel size for the given width that keeps the logo's proportions.
    fn pixel_size(&self, width: f32) -> [usize; 2] {
        let (source_width, source_height) = self.source.dimensions();
        let height = width * source_height as f32 / source_width as f32;
        [width, height].map(|side| side.round().max(1.0) as usize)
    }

    fn scaled(&self, [width, height]: [usize; 2]) -> egui::ColorImage {
        let scaled = imageops::resize(
            &self.source,
            width as u32,
            height as u32,
            imageops::FilterType::Triangle,
        );
        egui::ColorImage::from_rgba_premultiplied([width, height], &scaled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_is_a_square_image() {
        let icon = icon().unwrap();
        assert_eq!(icon.width, icon.height);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }

    #[test]
    fn logo_scales_to_whole_pixels_and_keeps_its_proportions() {
        let logo = Logo::new().unwrap();
        for width in [180.0, 225.0, 270.0, 360.0] {
            let [w, h] = logo.pixel_size(width);
            assert_eq!(w, width as usize);
            assert!((h as f32 - width * 497.0 / 1600.0).abs() <= 0.5, "{width}");
            assert_eq!(logo.scaled([w, h]).resolution(), [w, h]);
        }
    }

    #[test]
    fn scaled_logo_has_smooth_edges_without_halos() {
        let logo = Logo::new().unwrap();
        let scaled = logo.scaled(logo.pixel_size(180.0));
        assert!(scaled.pixels().iter().any(|p| (1..255).contains(&p.a())));
        for pixel in scaled.pixels() {
            let [r, g, b, a] = pixel.to_array();
            assert!(r.max(g).max(b) <= a, "{pixel:?}");
        }
    }
}
