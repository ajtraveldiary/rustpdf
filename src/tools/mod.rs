pub mod compress_pdf;
pub mod images_to_pdf;
pub mod merge_pdf;
pub mod ocr_pdf;
pub mod organize_pdf;
pub mod pdf_to_images;
pub mod split_pdf;
pub mod unlock_pdf;

use std::path::Path;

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
    /// Whether this tool can open the file.
    fn accepts(&self, path: &Path) -> bool;
    /// What dropping `count` files on it will do.
    fn drop_text(&self, count: usize) -> String;
    /// Runs every frame, also while another screen is open. Files the tool made go in `recent`.
    fn update(&mut self, recent: &mut RecentFiles);
    /// `window` is the app window, for dialogs that open on top of it.
    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame);
}

/// Every tool in the app, in the order they are listed. Add new tools here.
pub fn all() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(merge_pdf::MergePdfTool::default()),
        Box::new(split_pdf::SplitPdfTool::default()),
        Box::new(organize_pdf::OrganizePdfTool::default()),
        Box::new(compress_pdf::CompressPdfTool::default()),
        Box::new(images_to_pdf::ImagesToPdfTool::default()),
        Box::new(pdf_to_images::PdfToImagesTool::default()),
        Box::new(ocr_pdf::OcrPdfTool::default()),
        Box::new(unlock_pdf::UnlockPdfTool::default()),
    ]
}
