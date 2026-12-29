pub mod merge_pdf;

use eframe::egui::{self, Color32};

use crate::recent::RecentFiles;

/// One entry in the tool list, and the screen it opens.
pub trait Tool {
    fn name(&self) -> &'static str;
    /// What it does, in a few words, for its card on Home.
    fn description(&self) -> &'static str;
    /// One of the glyphs in [`crate::theme::icon`].
    fn icon(&self) -> &'static str;
    /// The colour of its icon on Home.
    fn color(&self) -> Color32;
    /// What dropping `count` files on it will do.
    fn drop_text(&self, count: usize) -> String;
    /// Runs every frame, also while another screen is open. Files the tool made go in `recent`.
    fn update(&mut self, recent: &mut RecentFiles);
    /// `window` is the app window, for dialogs that open on top of it.
    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame);
}

/// Every tool in the app, in the order they are listed. Add new tools here.
pub fn all() -> Vec<Box<dyn Tool>> {
    vec![Box::new(merge_pdf::MergePdfTool::default())]
}
