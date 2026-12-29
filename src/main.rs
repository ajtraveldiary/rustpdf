// Release builds open without a console window behind them.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use toolkit::app::ToolkitApp;

const WINDOW_SIZE: [f32; 2] = [1080.0, 720.0];
const MIN_WINDOW_SIZE: [f32; 2] = [640.0, 460.0];

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE),
        ..Default::default()
    };
    eframe::run_native("Toolkit", options, Box::new(|cc| Ok(Box::new(ToolkitApp::new(&cc.egui_ctx)))))
}
