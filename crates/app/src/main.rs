//! Desktop user interface entry point.

// Release builds must not open a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod allocations;
mod app;
mod brand;
mod error_report;
mod fonts;
mod panel;
mod preview;
#[cfg(test)]
mod screen;
mod settings;
mod sound;
mod templates;
mod theme;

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
        viewport: egui::ViewportBuilder::default()
            .with_title(brand::NAME)
            .with_icon(brand::icon()?)
            .with_inner_size(app::WINDOW_SIZE)
            .with_min_inner_size(app::MIN_WINDOW_SIZE),
        ..Default::default()
    };
    eframe::run_native(
        brand::NAME,
        options,
        Box::new(|cc| Ok(Box::new(StudioApp::new(cc)?))),
    )?;
    Ok(())
}
