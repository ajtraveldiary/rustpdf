// Release builds open without a console window behind them.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use toolkit::app::ToolkitApp;
use toolkit::recent::RecentFiles;
use toolkit::update::Updates;

const ICON: &[u8] = include_bytes!("../assets/icon/icon.png");
const WINDOW_SIZE: [f32; 2] = [1280.0, 800.0];
const MIN_WINDOW_SIZE: [f32; 2] = [760.0, 540.0];

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("the icon is a PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE),
        ..Default::default()
    };
    eframe::run_native(
        "Toolkit",
        options,
        Box::new(|cc| {
            let app = ToolkitApp::new(&cc.egui_ctx, RecentFiles::of_this_user());
            Updates::of_this_app().remove_leftovers();
            Ok(Box::new(app))
        }),
    )
}
