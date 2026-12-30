//! The whole window, driven the way a person would, without opening one.

// Every test file uses a different part of this.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::accesskit::Role;
use eframe::egui::{DroppedFile, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use toolkit::app::ToolkitApp;
use toolkit::recent::RecentFiles;
use toolkit::tools::scan_to_pdf::ScanToPdfTool;

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug)]
struct FileFromExplorer(PathBuf);

impl DroppedFile for FileFromExplorer {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

pub fn open_app() -> Harness<'static, ToolkitApp> {
    open_app_with(RecentFiles::default())
}

pub fn open_app_with(recent: RecentFiles) -> Harness<'static, ToolkitApp> {
    Harness::builder().with_size(vec2(1280.0, 800.0)).build_eframe(|cc| ToolkitApp::new(&cc.egui_ctx, recent))
}

/// With a scanner of the test's own.
pub fn open_app_to_scan(scan: ScanToPdfTool) -> Harness<'static, ToolkitApp> {
    Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .build_eframe(|cc| ToolkitApp::with_scan_tool(&cc.egui_ctx, RecentFiles::default(), scan))
}

pub fn drop_on(app: &mut Harness<'_, ToolkitApp>, paths: &[PathBuf]) {
    app.input_mut().dropped_files =
        paths.iter().map(|path| Arc::new(FileFromExplorer(path.clone())) as _).collect();
    app.step();
}

/// Pages are read on other threads, so results arrive a few frames later.
pub fn wait_until(app: &mut Harness<'_, ToolkitApp>, ready: impl Fn(&Harness<'_, ToolkitApp>) -> bool) {
    let start = Instant::now();
    while !ready(app) {
        assert!(start.elapsed() < PATIENCE, "nothing happened; buttons: {:?}", buttons(app));
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(8);
}

/// What a screen reader would say about each button.
pub fn buttons(app: &Harness<'_, ToolkitApp>) -> Vec<String> {
    app.query_all_by_role(Role::Button).filter_map(|node| node.accesskit_node().label()).collect()
}

pub fn has_button(app: &Harness<'_, ToolkitApp>, label: &str) -> bool {
    app.query_by_role_and_label(Role::Button, label).is_some()
}

pub fn click(app: &mut Harness<'_, ToolkitApp>, label: &str) {
    app.get_by_role_and_label(Role::Button, label).click();
    app.run_steps(4);
}
