//! Desktop user interface entry point.

// Release builds must not open a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod error_report;

use std::process::ExitCode;

use eframe::egui;

const APP_TITLE: &str = "Fizik Video Stüdyosu";

fn main() -> ExitCode {
    error_report::install_panic_hook();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 600.0]),
        ..Default::default()
    };

    match eframe::run_native(APP_TITLE, options, Box::new(|_| Ok(Box::new(StudioApp)))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error_report::show(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

struct StudioApp;

impl eframe::App for StudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.heading("Fizik Video Stüdyosu'na hoş geldin");
            });
        });
    }
}
