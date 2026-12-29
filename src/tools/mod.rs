pub mod merge_pdf;

use eframe::egui;

/// One entry in the tool list, and the screen it opens.
pub trait Tool {
    fn name(&self) -> &'static str;
    /// One of the glyphs in [`crate::theme::icon`].
    fn icon(&self) -> &'static str;
    /// `window` is the app window, for dialogs that open on top of it.
    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame);
}

/// Every tool in the app, in the order they are listed. Add new tools here.
pub fn all() -> Vec<Box<dyn Tool>> {
    vec![Box::new(merge_pdf::MergePdfTool::default())]
}
