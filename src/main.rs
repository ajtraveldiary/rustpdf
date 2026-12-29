// Release builds open without a console window behind them.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use toolkit::app::ToolkitApp;

const WINDOW_SIZE: [f32; 2] = [860.0, 580.0];
const MIN_WINDOW_SIZE: [f32; 2] = [600.0, 400.0];

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE),
        ..Default::default()
    };
    eframe::run_native("Toolkit", options, Box::new(|_| Ok(Box::new(ToolkitApp::default()))))
}
