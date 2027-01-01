//! Scans pages, and puts them in one PDF with pages of other PDFs.

mod panel;
mod scanning;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Color32};
use tempfile::TempDir;

use self::panel::ScannerPanel;
use crate::drop_hint;
use crate::folders;
use crate::pdf::render::is_pdf;
use crate::pdf::{Assembled, assemble, check_output_is_not_an_input};
use crate::recent::RecentFiles;
use crate::scanner::{ScanError, Scanners, Whites, WindowsScanners};
use crate::screen::desk::{DeskView, Heading, Wanted};
use crate::screen::job::{Done, Work};
use crate::screen::save::{Compressed, Plan, SavePanel};
use crate::screen::{MARGIN, invitation, page_count_text, side_width};
use crate::theme::{COLORS, icon, tool_color};
use crate::tools::Tool;

const NAME: &str = "Scan to PDF";

pub struct ScanToPdfTool {
    scanner: ScannerPanel,
    view: DeskView,
    /// Whether pages were scanned since the last time something was saved.
    has_new_scans: bool,
    /// Where scanned pages are until the app closes. After `view`, which may still be saving them when all
    /// this is dropped.
    scans: Option<TempDir>,
}

impl Default for ScanToPdfTool {
    fn default() -> Self {
        Self::new(Arc::new(WindowsScanners), &folders::documents(), Whites::of_this_user())
    }
}

impl Tool for ScanToPdfTool {
    fn name(&self) -> &'static str {
        NAME
    }

    fn description(&self) -> &'static str {
        "Scan, add PDFs, combine"
    }

    fn icon(&self) -> &'static str {
        icon::SCAN
    }

    fn color(&self) -> Color32 {
        tool_color::PINK
    }

    fn accepts(&self, path: &Path) -> bool {
        is_pdf(path)
    }

    fn drop_text(&self, count: usize) -> String {
        self.view.drop_text(count)
    }

    fn is_busy(&self) -> bool {
        self.view.save.is_busy()
    }

    fn update(&mut self, recent: &mut RecentFiles) {
        if self.view.save.update(recent) {
            self.has_new_scans = false;
        }
        for page in self.scanner.update() {
            self.view.add_scan(page);
            self.has_new_scans = true;
        }
    }

    fn unsaved(&self) -> Option<&'static str> {
        let has_unsaved = self.scanner.is_scanning() || self.has_new_scans && self.view.desk().has_scans();
        has_unsaved.then_some("Your scans are not saved yet. Closing Toolkit throws them away.")
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        if self.view.begin(ui, window) {
            self.overview(ui, window);
        }
        drop_hint::paint(ui, |count| self.drop_text(count));
    }
}

impl ScanToPdfTool {
    /// New files go in `folder`, unless a PDF is added first: then they go beside it.
    pub fn new(scanners: Arc<dyn Scanners>, folder: &Path, whites: Whites) -> Self {
        let mut save = SavePanel::named("scan");
        save.suggest_folder(folder);
        Self {
            scanner: ScannerPanel::new(scanners, whites),
            view: DeskView::new(save, false),
            has_new_scans: false,
            scans: None,
        }
    }

    fn overview(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let frame = egui::Frame::new().fill(COLORS.surface);
        egui::Panel::right("side")
            .exact_size(side_width(ui))
            .resizable(false)
            .frame(frame.inner_margin(20.0))
            .show(ui, |ui| self.side(ui, window));
        egui::Panel::top("heading")
            .show_separator_line(false)
            .frame(frame.inner_margin(egui::Margin::symmetric(MARGIN, 18)))
            .show(ui, |ui| {
                let is_empty = self.view.desk().cards().is_empty();
                // On an empty desk without a scanner, the large button does the same.
                let can_add = !is_empty || self.scanner.is_ready() || self.scanner.is_scanning();
                self.view.heading(ui, window, &Heading { name: NAME, can_add, can_sort: false });
            });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if self.view.desk().cards().is_empty() {
                self.empty(ui, window);
            } else {
                self.view.grid(ui, &|_, card| card.origin().unwrap_or_default());
            }
        });
    }

    fn empty(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let can_scan = self.scanner.is_ready();
        let button = if can_scan { "Start scanning" } else { "Add PDFs" };
        let hint = "Pages and PDFs come together here, and you choose which go in the new PDF.";
        let look = (icon::SCAN, tool_color::PINK);
        if invitation(ui, look, "Scan pages or drop PDFs here", hint, button) {
            if can_scan { self.start_scan(ui.ctx()) } else { self.view.pick_files(window) }
        }
    }

    /// Scanning on top, and saving at the bottom once there is something to save.
    fn side(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        if !self.view.desk().cards().is_empty() || self.view.save.is_busy() {
            let plan = self.plan();
            egui::Panel::bottom("save")
                .frame(egui::Frame::new().inner_margin(egui::Margin { top: 16, ..Default::default() }))
                .show(ui, |ui| {
                    if let Some(order) = self.view.save.show(ui, window, &plan) {
                        let work = self.work();
                        self.view.start(ui.ctx(), order, work);
                    }
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                if self.scanner.show(ui, !self.view.save.is_busy()) {
                    self.start_scan(ui.ctx());
                }
            });
        });
    }

    fn plan(&mut self) -> Plan {
        let wanted: Wanted = self.view.wanted();
        let is_scanning = self.scanner.is_scanning();
        let until_finished = (COLORS.muted, "You can export once the scan is finished.".to_string());
        Plan {
            ending: ".pdf",
            compressed: Some(Compressed::PDF),
            action: match wanted.page_count() {
                Some(pages) => format!("Export {}", page_count_text(pages)),
                None => "Export".to_string(),
            },
            busy: "Making the PDF…",
            ready: !wanted.is_empty() && !is_scanning,
            hint: if is_scanning && !wanted.is_empty() { Some(until_finished) } else { wanted.hint() },
        }
    }

    fn work(&self) -> Work {
        let (files, parts) = self.view.desk().parts();
        let originals = self.view.desk().originals();
        Box::new(move |output, if_taken, progress| {
            check_output_is_not_an_input(&originals, output)?;
            let Assembled { page_count, warnings, .. } =
                assemble(&files, &parts, output, if_taken, progress)?;
            Ok(Done { summary: page_count_text(page_count), warnings, ..Done::default() })
        })
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        match self.scans_folder() {
            Ok(folder) => self.scanner.start(ctx, &folder),
            Err(error) => self.scanner.say(ScanError::Store(error).to_string()),
        }
    }

    fn scans_folder(&mut self) -> io::Result<PathBuf> {
        let scans = match self.scans.take() {
            Some(scans) => scans,
            None => tempfile::Builder::new().prefix("toolkit scans ").tempdir()?,
        };
        Ok(self.scans.insert(scans).path().to_path_buf())
    }
}
