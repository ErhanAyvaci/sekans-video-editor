//! Desktop user interface entry point.

// Release builds must not open a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod allocations;
mod app;
mod brand;
mod editor;
mod error_report;
mod export;
mod fonts;
mod panel;
mod preview;
#[cfg(test)]
mod screen;
mod settings;
mod sound;
mod templates;
mod theme;
mod threads;
mod trial;
mod widgets;

use std::{error::Error, process::ExitCode};

use eframe::egui;

use app::StudioApp;

fn main() -> ExitCode {
    error_report::install_panic_hook();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error_report::show(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let options = eframe::NativeOptions {
        viewport: window(trial::is_in_background()).with_icon(brand::icon()?),
        ..Default::default()
    };
    eframe::run_native(
        brand::NAME,
        options,
        Box::new(|cc| Ok(Box::new(StudioApp::new(cc)?))),
    )?;
    Ok(())
}

/// Far to the left of any screen.
const OUT_OF_SIGHT: egui::Pos2 = egui::pos2(-20_000.0, 0.0);

fn window(is_in_background: bool) -> egui::ViewportBuilder {
    let window = egui::ViewportBuilder::default()
        .with_title(brand::NAME)
        .with_inner_size(app::WINDOW_SIZE)
        .with_min_inner_size(app::MIN_WINDOW_SIZE);
    if is_in_background {
        window
            .with_position(OUT_OF_SIGHT)
            .with_active(false)
            .with_taskbar(false)
    } else {
        window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_trial_hides_the_window() {
        let usual = window(false);
        assert_eq!(
            (usual.position, usual.active, usual.taskbar),
            (None, None, None)
        );
        let hidden = window(true);
        assert_eq!(hidden.position, Some(OUT_OF_SIGHT));
        assert_eq!((hidden.active, hidden.taskbar), (Some(false), Some(false)));
        assert_eq!(hidden.inner_size, usual.inner_size);
    }
}
