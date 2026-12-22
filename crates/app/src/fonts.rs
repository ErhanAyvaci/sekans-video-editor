//! The typeface of Windows for the interface.
//!
//! It is read from the font folder of the computer and never shipped with the program. Without it
//! the typeface built into egui stays.

use std::{env, fs, path::PathBuf, sync::Arc};

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// File names of Segoe UI and Segoe UI Semibold.
const REGULAR: &str = "segoeui.ttf";
const SEMIBOLD: &str = "seguisb.ttf";
/// Larger files are not one of these two.
const LARGEST: u64 = 20_000_000;

/// The family of titles. Usable after [`install`], whichever files were found.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions(load(REGULAR), load(SEMIBOLD)));
}

fn load(file: &str) -> Option<Vec<u8>> {
    let folder = PathBuf::from(env::var_os("WINDIR")?).join("Fonts");
    let path = folder.join(file);
    if fs::metadata(&path).ok()?.len() > LARGEST {
        return None;
    }
    fs::read(path).ok().filter(|font| is_font(font))
}

fn definitions(regular: Option<Vec<u8>>, semibold_file: Option<Vec<u8>>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut names = fonts.families[&FontFamily::Proportional].clone();
    // The fonts of egui stay behind the new ones, for what those cannot write.
    if let Some(font) = regular {
        fonts.font_data.insert(REGULAR.to_owned(), data(font));
        names.insert(0, REGULAR.to_owned());
        fonts
            .families
            .insert(FontFamily::Proportional, names.clone());
    }
    if let Some(font) = semibold_file {
        fonts.font_data.insert(SEMIBOLD.to_owned(), data(font));
        names.insert(0, SEMIBOLD.to_owned());
    }
    fonts.families.insert(semibold(), names);
    fonts
}

fn data(font: Vec<u8>) -> Arc<FontData> {
    Arc::new(FontData::from_owned(font))
}

/// Whether the file is a complete TrueType font. egui stops the program when it is not.
fn is_font(file: &[u8]) -> bool {
    let number = |start: usize, length: usize| {
        let bytes = file.get(start..start + length)?;
        Some(bytes.iter().fold(0, |n, byte| n << 8 | usize::from(*byte)))
    };
    if number(0, 4) != Some(0x0001_0000) {
        return false;
    }
    let Some(tables) = number(4, 2) else {
        return false;
    };
    let mut required = [
        b"cmap", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp",
    ]
    .to_vec();
    for entry in (0..tables).map(|index| 12 + 16 * index) {
        let (Some(start), Some(length)) = (number(entry + 8, 4), number(entry + 12, 4)) else {
            return false;
        };
        if start + length > file.len() {
            return false;
        }
        required.retain(|name| file[entry..entry + 4] != name[..]);
    }
    required.is_empty()
}

#[cfg(test)]
mod tests {
    use eframe::egui::FontId;

    use super::*;

    const TURKISH: &str = "çğıöşü ÇĞİÖŞÜ âîû ₺ “ ” ‘ ’ … % 0123456789";

    /// Whether every character of `text` can be written with these fonts alone.
    fn writes(fonts: FontDefinitions, family: FontFamily, text: &str) -> bool {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        ctx.fonts_mut(|fonts| fonts.has_glyphs(&FontId::new(14.0, family), text))
    }

    #[test]
    fn the_typeface_of_windows_writes_turkish() {
        for file in [REGULAR, SEMIBOLD] {
            let Some(font) = load(file) else {
                eprintln!("ATLANDI: {file} bu bilgisayarda yok");
                continue;
            };
            // Without the fonts of egui, which would fill in for missing letters.
            let mut fonts = FontDefinitions::empty();
            fonts.font_data.insert(file.to_owned(), data(font));
            let names = vec![file.to_owned()];
            fonts.families.insert(FontFamily::Proportional, names);
            assert!(writes(fonts, FontFamily::Proportional, TURKISH), "{file}");
        }
    }

    #[test]
    fn both_families_work_whichever_files_are_missing() {
        let text = TURKISH.replace('₺', "");
        for regular in [None, load(REGULAR)] {
            for bold in [None, load(SEMIBOLD)] {
                for family in [FontFamily::Proportional, semibold()] {
                    let fonts = definitions(regular.clone(), bold.clone());
                    assert!(writes(fonts, family, &text));
                }
            }
        }
    }

    #[test]
    fn damaged_files_are_left_out() {
        assert!(!is_font(b""));
        assert!(!is_font(b"not a font at all"));
        assert!(!is_font(&[0, 1, 0, 0, 0xff, 0xff]));
        if let Some(font) = load(REGULAR) {
            assert!(is_font(&font));
            for length in [3, 5, 100, font.len() / 2] {
                assert!(!is_font(&font[..length]), "{length}");
            }
        }
        assert_eq!(load("sekans-boyle-bir-yazi-tipi-yok.ttf"), None);
    }
}
