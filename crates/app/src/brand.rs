//! Product name and window icon. The image is compiled into the program.

use std::error::Error;

use eframe::{egui, icon_data};

pub const NAME: &str = "Sekans";

const ICON_PNG: &[u8] = include_bytes!("../../../assets/brand/sekans-icon.png");

/// Icon for the title bar and the taskbar.
pub fn icon() -> Result<egui::IconData, Box<dyn Error>> {
    Ok(icon_data::from_png_bytes(ICON_PNG)?)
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
}
