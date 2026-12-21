//! Desktop user interface entry point.

// Release builds must not open a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod brand;
mod error_report;
mod preview;
mod theme;

use std::{error::Error, process::ExitCode};

use eframe::egui;

use brand::Logo;
use preview::Preview;

const LOGO_WIDTH: f32 = 180.0;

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
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        brand::NAME,
        options,
        Box::new(|cc| Ok(Box::new(StudioApp::new(cc)?))),
    )?;
    Ok(())
}

struct StudioApp {
    logo: Logo,
    preview: Preview,
}

impl StudioApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        theme::apply(&cc.egui_ctx);
        let state = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("eframe started without its wgpu renderer")?;
        Ok(Self {
            logo: Logo::new()?,
            preview: Preview::new(state)?,
        })
    }
}

impl eframe::App for StudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let gap = theme::GAP;
        let card = egui::Frame::new()
            .corner_radius(theme::CARD_RADIUS)
            .inner_margin(gap);
        let backdrop = egui::Frame::new().fill(theme::BACKDROP).inner_margin(gap);

        egui::CentralPanel::default()
            .frame(backdrop)
            .show(ui, |ui| {
                egui::Panel::left("brand")
                    .resizable(false)
                    .show_separator_line(false)
                    .exact_size(LOGO_WIDTH + 2.0 * f32::from(gap))
                    .frame(card.fill(theme::GROUND))
                    .show(ui, |ui| self.logo.show(ui, LOGO_WIDTH));

                let mut stage = card.fill(theme::STAGE).inner_margin(gap / 2);
                stage.outer_margin.left = gap;
                egui::CentralPanel::default()
                    .frame(stage)
                    .show(ui, |ui| self.preview.show(ui));
            });
    }
}
