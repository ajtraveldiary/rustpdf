use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use eframe::egui;

use super::{MergeReport, merge_files};
use crate::tools::Tool;

const DEFAULT_OUTPUT_NAME: &str = "merged.pdf";
const MIN_FILES: usize = 2;
/// Symbols must exist in the built-in fonts; anything else is drawn as an empty box.
const DRAG_ICON: &str = "☰";
const UP_ICON: &str = "⬆";
const DOWN_ICON: &str = "⬇";
const REMOVE_ICON: &str = "✖";
/// Space kept under the file list for the Merge button and the result.
const FOOTER_HEIGHT: f32 = 150.0;

struct Outcome {
    output: PathBuf,
    result: Result<MergeReport, String>,
}

#[derive(Default)]
pub struct MergePdfTool {
    files: Vec<PathBuf>,
    /// Delivers the outcome of the merge that is running, if there is one.
    running: Option<Receiver<Outcome>>,
    outcome: Option<Result<(PathBuf, MergeReport), String>>,
    /// Dropped files that were left out because they are not PDFs.
    skipped: usize,
}

/// A change to the file list, applied after the list has been drawn.
#[derive(Debug, Clone, Copy)]
enum ListChange {
    Move { from: usize, to: usize },
    Remove(usize),
}

impl Tool for MergePdfTool {
    fn name(&self) -> &'static str {
        "Merge PDF"
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        self.collect_outcome();
        ui.add_space(8.0);
        ui.heading("Merge PDF");
        ui.label("Joins PDFs into one, in the order below. Text stays selectable.");
        ui.add_space(8.0);
        ui.add_enabled_ui(self.running.is_none(), |ui| {
            if ui.is_enabled() {
                self.accept_dropped_files(ui);
            }
            self.toolbar(ui, window);
            ui.add_space(4.0);
            self.file_list(ui);
            ui.add_space(8.0);
            self.merge_button(ui, window);
        });
        ui.add_space(8.0);
        self.status(ui);
    }
}

impl MergePdfTool {
    fn toolbar(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        ui.horizontal(|ui| {
            if ui.button("Add PDFs…").clicked()
                && let Some(paths) = pdf_dialog(window).pick_files()
            {
                self.add_files(paths);
            }
            if ui.add_enabled(!self.files.is_empty(), egui::Button::new("Clear list")).clicked() {
                self.files = Vec::new();
                self.outcome = None;
            }
        });
    }

    fn accept_dropped_files(&mut self, ui: &egui::Ui) {
        let dropped: Vec<PathBuf> =
            ui.input(|input| input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (pdfs, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_pdf(path));
        self.files.extend(pdfs);
        self.skipped = others.len();
        self.outcome = None;
    }

    fn file_list(&mut self, ui: &mut egui::Ui) {
        let height = (ui.available_height() - FOOTER_HEIGHT).max(80.0);
        let mut change = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height);
            if self.files.is_empty() {
                ui.centered_and_justified(|ui| ui.label("Drop PDFs here, or click Add PDFs"));
                return;
            }
            egui::ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| {
                for index in 0..self.files.len() {
                    change = self.file_row(ui, index).or(change);
                }
            });
        });
        if let Some(change) = change {
            self.files = with_change(&self.files, change);
            self.outcome = None;
        }
    }

    fn file_row(&self, ui: &mut egui::Ui, index: usize) -> Option<ListChange> {
        let path = &self.files[index];
        let is_last = index + 1 == self.files.len();
        let mut change = None;
        let row = ui.horizontal(|ui| {
            ui.dnd_drag_source(egui::Id::unique(("merge_pdf_row", index)), index, |ui| {
                ui.weak(DRAG_ICON).on_hover_text("Drag to reorder");
            });
            ui.label(format!("{}.", index + 1));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(REMOVE_ICON).on_hover_text("Remove from the list").clicked() {
                    change = Some(ListChange::Remove(index));
                }
                let down = ui.add_enabled(!is_last, egui::Button::new(DOWN_ICON));
                if down.on_hover_text("Move down").clicked() {
                    change = Some(ListChange::Move { from: index, to: index + 1 });
                }
                let up = ui.add_enabled(index > 0, egui::Button::new(UP_ICON));
                if up.on_hover_text("Move up").clicked() {
                    change = Some(ListChange::Move { from: index, to: index - 1 });
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let label = egui::Label::new(file_name(path)).truncate();
                    ui.add(label).on_hover_text(path.display().to_string());
                });
            });
        });
        if row.response.dnd_hover_payload::<usize>().is_some() {
            let color = ui.visuals().selection.stroke.color;
            ui.painter().rect_stroke(row.response.rect, 2.0, (1.0, color), egui::StrokeKind::Outside);
        }
        if let Some(from) = row.response.dnd_release_payload::<usize>() {
            change = Some(ListChange::Move { from: *from, to: index });
        }
        change
    }

    fn merge_button(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        ui.horizontal(|ui| {
            let enough = self.files.len() >= MIN_FILES;
            if ui.add_enabled(enough, egui::Button::new("Merge and save as…")).clicked()
                && let Some(output) = self.ask_where_to_save(window)
            {
                self.start_merge(ui.ctx().clone(), output);
            }
            if !enough {
                ui.weak("Add at least two PDFs.");
            }
        });
    }

    fn ask_where_to_save(&self, window: &eframe::Frame) -> Option<PathBuf> {
        let dialog = pdf_dialog(window).set_file_name(DEFAULT_OUTPUT_NAME);
        match self.files.first().and_then(|file| file.parent()) {
            Some(folder) => dialog.set_directory(folder).save_file(),
            None => dialog.save_file(),
        }
    }

    /// Merges on another thread so the window keeps responding.
    fn start_merge(&mut self, ctx: egui::Context, output: PathBuf) {
        let (sender, receiver) = channel();
        let files = self.files.clone();
        thread::spawn(move || {
            // Wakes the window when this thread ends, even if the merge panics.
            let _wake = RepaintOnDrop(ctx);
            let result = merge_files(&files, &output).map_err(|error| error.to_string());
            // Sending only fails when the window has been closed, and then nobody is waiting.
            let _ = sender.send(Outcome { output, result });
        });
        self.running = Some(receiver);
        self.outcome = None;
        self.skipped = 0;
    }

    fn collect_outcome(&mut self) {
        let Some(receiver) = &self.running else {
            return;
        };
        self.outcome = match receiver.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Outcome { output, result }) => Some(result.map(|report| (output, report))),
            Err(TryRecvError::Disconnected) => {
                Some(Err("The merge stopped unexpectedly. One of the PDFs may be damaged.".to_string()))
            }
        };
        self.running = None;
    }

    fn status(&self, ui: &mut egui::Ui) {
        if self.running.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Merging…");
            });
        }
        if self.skipped > 0 {
            ui.colored_label(ui.visuals().warn_fg_color, format!("Not PDFs, left out: {}", self.skipped));
        }
        egui::ScrollArea::vertical().show(ui, |ui| match &self.outcome {
            Some(Ok((output, report))) => show_success(ui, output, report),
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None => {}
        });
    }
}

struct RepaintOnDrop(egui::Context);

impl Drop for RepaintOnDrop {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

fn show_success(ui: &mut egui::Ui, output: &Path, report: &MergeReport) {
    ui.strong(format!("Saved {} ({} pages)", file_name(output), report.page_count));
    ui.weak(output.display().to_string());
    for warning in &report.warnings {
        ui.colored_label(ui.visuals().warn_fg_color, format!("• {warning}"));
    }
}

/// Belongs to the app window, so it stays in front of it.
fn pdf_dialog(window: &eframe::Frame) -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_parent(window)
}

fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn with_change(files: &[PathBuf], change: ListChange) -> Vec<PathBuf> {
    let mut files = files.to_vec();
    match change {
        ListChange::Remove(index) => {
            files.remove(index);
        }
        ListChange::Move { from, to } => {
            let file = files.remove(from);
            files.insert(to, file);
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use eframe::egui::epaint::TextOptions;
    use eframe::egui::epaint::text::Fonts;

    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn every_icon_can_be_drawn() {
        let mut fonts = Fonts::new(TextOptions::default(), egui::FontDefinitions::default());
        let mut can_draw = |icon| fonts.has_glyphs(&egui::FontId::default(), icon);

        for icon in [DRAG_ICON, UP_ICON, DOWN_ICON, REMOVE_ICON] {
            assert!(can_draw(icon), "{icon} is missing");
        }
        assert!(!can_draw("\u{E000}"), "a missing icon is noticed");
    }

    #[test]
    fn moves_files_up_and_down_the_list() {
        let files = paths(&["a", "b", "c"]);

        let down = with_change(&files, ListChange::Move { from: 0, to: 2 });
        let up = with_change(&files, ListChange::Move { from: 2, to: 0 });

        assert_eq!(down, paths(&["b", "c", "a"]));
        assert_eq!(up, paths(&["c", "a", "b"]));
    }

    #[test]
    fn removes_one_file_from_the_list() {
        let files = paths(&["a", "b", "a"]);

        assert_eq!(with_change(&files, ListChange::Remove(0)), paths(&["b", "a"]));
    }

    #[test]
    fn only_adds_pdfs_and_counts_the_rest() {
        let mut tool = MergePdfTool::default();

        tool.add_files(paths(&["one.pdf", "notes.txt", "TWO.PDF"]));

        assert_eq!(tool.files, paths(&["one.pdf", "TWO.PDF"]));
        assert_eq!(tool.skipped, 1);
    }

    #[test]
    fn reports_a_merge_that_stopped_without_an_answer() {
        let (sender, receiver) = channel();
        let mut tool = MergePdfTool { running: Some(receiver), ..Default::default() };
        drop(sender);

        tool.collect_outcome();

        assert!(tool.running.is_none());
        assert!(matches!(tool.outcome, Some(Err(_))));
    }
}
