//! The Merge PDF screen: actions on top, the PDFs on a table, the result below.

mod cells;
mod grid;
mod job;
mod paper;
mod viewer;

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Key, KeyboardShortcut, Modifiers, Rect, Stroke, StrokeKind, vec2};

use self::grid::{Action, Grid};
use self::job::{MergeJob, Saved};
use self::viewer::Viewer;
use super::files::{FileList, file_name, is_pdf};
use super::previews::Previews;
use crate::theme::{self, icon};
use crate::tools::Tool;

const DEFAULT_OUTPUT_NAME: &str = "merged.pdf";
const MIN_FILES: usize = 2;
const CARD_WIDTHS: std::ops::RangeInclusive<f32> = 150.0..=320.0;
const DEFAULT_CARD_WIDTH: f32 = 200.0;
const MAX_WARNINGS_HEIGHT: f32 = 84.0;
const ADD_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const UNDO_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);

pub struct MergePdfTool {
    list: FileList,
    /// Made when the tool is first shown, because it needs the window.
    previews: Option<Previews>,
    grid: Grid,
    viewer: Option<Viewer>,
    card_width: f32,
    running: Option<MergeJob>,
    outcome: Option<Result<Saved, String>>,
    /// Why Windows could not open or show a file.
    open_problem: Option<String>,
    /// Added files that were left out because they are not PDFs.
    skipped: usize,
}

impl Default for MergePdfTool {
    fn default() -> Self {
        Self {
            list: FileList::default(),
            previews: None,
            grid: Grid::default(),
            viewer: None,
            card_width: DEFAULT_CARD_WIDTH,
            running: None,
            outcome: None,
            open_problem: None,
            skipped: 0,
        }
    }
}

impl Tool for MergePdfTool {
    fn name(&self) -> &'static str {
        "Merge PDF"
    }

    fn icon(&self) -> &'static str {
        icon::DOCUMENTS
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        self.previews.get_or_insert_with(|| Previews::new(ui.ctx())).update(ui.ctx());
        if let Some(result) = self.running.as_ref().and_then(MergeJob::result) {
            self.running = None;
            self.outcome = Some(result);
        }
        if self.running.is_none() {
            self.accept_dropped_files(ui);
            // Inside a PDF the list is out of sight, so nothing should change it unseen.
            if self.viewer.is_none() {
                self.shortcuts(ui, window);
            }
        }
        if !self.look_inside(ui) {
            self.overview(ui, window);
        }
        paint_drop_hint(ui, self.running.is_some());
    }
}

impl MergePdfTool {
    /// Shows the open PDF. Returns `false` if none is open.
    fn look_inside(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(viewer), Some(previews)) = (&mut self.viewer, &mut self.previews) else {
            return false;
        };
        let file = self.list.files().iter().find(|file| file.id == viewer.file);
        let open = file.is_some_and(|file| viewer.show(ui, file, previews));
        if !open {
            self.grid.focus(viewer.file);
            self.viewer = None;
            ui.ctx().request_repaint();
        }
        true
    }

    fn overview(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let colors = theme::palette(ui);
        let bar = egui::Frame::new().fill(colors.surface).inner_margin(egui::Margin::symmetric(16, 10));
        let empty = self.list.files().is_empty();
        if !empty || self.list.can_undo() {
            egui::Panel::top("merge_actions").frame(bar).show(ui, |ui| self.toolbar(ui, window));
        }
        if !empty || self.skipped > 0 {
            egui::Panel::bottom("merge_status").frame(bar).show(ui, |ui| self.footer(ui, window));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(colors.table)).show(ui, |ui| {
            if empty {
                self.empty_table(ui, window);
            } else {
                self.table(ui);
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let Some(previews) = &mut self.previews else {
            return;
        };
        if ui.rect_contains_pointer(ui.max_rect()) {
            let zoom = ui.input(|input| input.zoom_delta());
            self.card_width = (self.card_width * zoom).clamp(*CARD_WIDTHS.start(), *CARD_WIDTHS.end());
        }
        let editable = self.running.is_none();
        match self.grid.show(ui, self.list.files(), previews, self.card_width, editable) {
            Some(Action::Look(file)) => self.viewer = Some(Viewer::new(file)),
            Some(Action::ShowInFolder(path)) => self.note_open_problem(&path, opener::reveal(&path)),
            Some(Action::Move { file, to }) => self.change(|list| list.move_to(file, to)),
            Some(Action::Remove(file)) => self.change(|list| list.remove(file)),
            None => {}
        }
    }

    fn empty_table(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let colors = theme::palette(ui);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.5 - 170.0).max(16.0));
            let (area, _) = ui.allocate_exact_size(vec2(150.0, 150.0), egui::Sense::hover());
            paper::paint_stack(ui.painter(), area.shrink2(vec2(22.0, 4.0)), None, 2, colors);
            ui.add_space(20.0);
            ui.label(egui::RichText::new("Drop PDFs here").font(theme::semibold(22.0)));
            ui.weak("Drag them into order by their pages, then merge. Text stays selectable.");
            ui.add_space(12.0);
            if theme::primary_button(ui, icon::ADD, "Add PDFs", true).clicked() {
                self.pick_files(window);
            }
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let editable = self.running.is_none();
        let count = self.list.files().len();
        ui.horizontal(|ui| {
            if count > 0 && theme::button(ui, icon::ADD, "Add PDFs", editable).clicked() {
                self.pick_files(window);
            }
            if count > 0 && theme::button(ui, icon::SORT, "Sort by name", editable && count > 1).clicked() {
                self.change(FileList::sort_by_name);
            }
            let undo = theme::icon_button(ui, icon::UNDO, "Undo (Ctrl+Z)", editable && self.list.can_undo());
            if undo.clicked() {
                self.change(FileList::undo);
            }
            if count > 0
                && theme::icon_button(ui, icon::CLEAR, "Remove all from the list", editable).clicked()
            {
                self.change(FileList::clear);
            }
            if count > 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let slider = egui::Slider::new(&mut self.card_width, CARD_WIDTHS).show_value(false);
                    ui.add(slider).on_hover_text("Page size on the table (Ctrl+scroll)");
                });
            }
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(false), |ui| {
            ui.set_height(36.0);
            let ready = self.running.is_none() && self.list.files().len() >= MIN_FILES;
            if theme::primary_button(ui, icon::DOCUMENTS, "Merge PDFs", ready).clicked()
                && let Some(output) = self.ask_where_to_save(window)
            {
                self.start_merge(ui.ctx().clone(), output);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.status(ui));
        });
        if let Some(problem) = &self.open_problem {
            ui.colored_label(theme::palette(ui).danger, problem);
        }
        if let Some(Ok(saved)) = &self.outcome
            && !saved.report.warnings.is_empty()
        {
            egui::ScrollArea::vertical().max_height(MAX_WARNINGS_HEIGHT).show(ui, |ui| {
                for warning in &saved.report.warnings {
                    ui.colored_label(theme::palette(ui).warning, warning);
                }
            });
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let colors = theme::palette(ui);
        if self.running.is_some() {
            ui.spinner();
            ui.label("Merging…");
            return;
        }
        if self.skipped > 0 {
            let files = if self.skipped == 1 { "1 file" } else { &format!("{} files", self.skipped) };
            ui.colored_label(colors.warning, format!("Left out {files}: only PDFs can be merged."));
            return;
        }
        let (path, opened) = match &self.outcome {
            None => {
                ui.label(self.summary());
                return;
            }
            Some(Err(message)) => {
                ui.colored_label(colors.danger, egui::RichText::new(icon::WARNING).font(theme::icons(16.0)));
                ui.add(egui::Label::new(message).wrap());
                return;
            }
            Some(Ok(saved)) => match show_saved(ui, saved) {
                Some(opened) => (saved.path.clone(), opened),
                None => return,
            },
        };
        self.note_open_problem(&path, opened);
    }

    fn summary(&mut self) -> String {
        let files = self.list.files();
        if files.len() < MIN_FILES {
            return "Add at least two PDFs to merge.".to_string();
        }
        let Some(previews) = &mut self.previews else {
            return String::new();
        };
        let counts: Vec<_> = files.iter().filter_map(|file| previews.page_count(file)).collect();
        let unopened = counts.iter().filter(|count| count.is_err()).count();
        if unopened > 0 {
            return format!("{} PDFs, {unopened} can't be opened", files.len());
        }
        if counts.len() < files.len() {
            return format!("{} PDFs", files.len());
        }
        let pages = counts.into_iter().flatten().sum();
        format!("{} PDFs, {}", files.len(), page_count_text(pages))
    }

    fn shortcuts(&mut self, ui: &egui::Ui, window: &eframe::Frame) {
        if ui.input_mut(|input| input.consume_shortcut(&ADD_SHORTCUT)) {
            self.pick_files(window);
        }
        let shift = ui.input(|input| input.modifiers.shift);
        if self.list.can_undo() && !shift && ui.input_mut(|input| input.consume_shortcut(&UNDO_SHORTCUT)) {
            self.change(FileList::undo);
        }
    }

    /// Changes the list. What was said about the previous one no longer applies.
    fn change(&mut self, change: impl FnOnce(&mut FileList)) {
        change(&mut self.list);
        self.outcome = None;
        self.open_problem = None;
        self.skipped = 0;
    }

    fn accept_dropped_files(&mut self, ui: &egui::Ui) {
        let dropped: Vec<PathBuf> =
            ui.input(|input| input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
    }

    fn pick_files(&mut self, window: &eframe::Frame) {
        if let Some(paths) = pdf_dialog(window).pick_files() {
            self.add_files(paths);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (pdfs, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_pdf(path));
        self.change(|list| list.add(pdfs));
        self.skipped = others.len();
    }

    fn ask_where_to_save(&self, window: &eframe::Frame) -> Option<PathBuf> {
        let dialog = pdf_dialog(window).set_file_name(DEFAULT_OUTPUT_NAME);
        match self.list.files().first().and_then(|file| file.path.parent()) {
            Some(folder) => dialog.set_directory(folder).save_file(),
            None => dialog.save_file(),
        }
    }

    fn start_merge(&mut self, ctx: egui::Context, output: PathBuf) {
        let files = self.list.files().iter().map(|file| file.path.clone()).collect();
        self.running = Some(MergeJob::start(ctx, files, output));
        self.outcome = None;
        self.open_problem = None;
        self.skipped = 0;
    }

    fn note_open_problem(&mut self, path: &Path, opened: Result<(), opener::OpenError>) {
        self.open_problem =
            opened.err().map(|error| format!("Windows could not open {}: {error}", file_name(path)));
    }
}

/// Offers what people do next with a merged PDF. Returns how it went if they chose something.
fn show_saved(ui: &mut egui::Ui, saved: &Saved) -> Option<Result<(), opener::OpenError>> {
    let colors = theme::palette(ui);
    ui.colored_label(colors.accent, egui::RichText::new(icon::DONE).font(theme::icons(16.0)));
    let text = format!("Saved {}, {}", file_name(&saved.path), page_count_text(saved.report.page_count));
    ui.label(text).on_hover_text(saved.path.display().to_string());
    if theme::button(ui, icon::OPEN, "Open", true).clicked() {
        return Some(opener::open(&saved.path));
    }
    theme::button(ui, icon::FOLDER, "Show in folder", true).clicked().then(|| opener::reveal(&saved.path))
}

/// Covers the window with an invitation while files are dragged over it.
fn paint_drop_hint(ui: &egui::Ui, merging: bool) {
    let hovering = ui.input(|input| input.raw.hovered_files.len());
    if hovering == 0 {
        return;
    }
    let colors = theme::palette(ui);
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("drop"));
    let painter = ui.ctx().layer_painter(layer);
    let area = ui.max_rect().shrink(12.0);
    painter.rect(
        area,
        theme::RADIUS,
        colors.table.gamma_multiply(0.85),
        Stroke::new(2.0, colors.accent),
        StrokeKind::Inside,
    );
    let text = match hovering {
        _ if merging => "Wait for the merge to finish".to_string(),
        1 => "Drop to add it".to_string(),
        _ => format!("Drop to add {hovering} files"),
    };
    let text = painter.layout_no_wrap(text, theme::semibold(18.0), colors.on_accent);
    let pill = Rect::from_center_size(area.center(), text.size() + vec2(40.0, 22.0));
    painter.rect_filled(pill, theme::RADIUS, colors.accent);
    let corner = Align2::CENTER_CENTER.align_size_within_rect(text.size(), pill).min;
    painter.galley(corner, text, colors.on_accent);
}

/// Belongs to the app window, so it stays in front of it.
fn pdf_dialog(window: &eframe::Frame) -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_parent(window)
}

fn page_count_text(count: usize) -> String {
    if count == 1 { "1 page".to_string() } else { format!("{count} pages") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_adds_pdfs_and_counts_the_rest() {
        let mut tool = MergePdfTool::default();

        tool.add_files(["one.pdf", "notes.txt", "TWO.PDF"].map(PathBuf::from).to_vec());

        let names: Vec<_> = tool.list.files().iter().map(|file| file.name()).collect();
        assert_eq!(names, ["one.pdf", "TWO.PDF"]);
        assert_eq!(tool.skipped, 1);
    }
}
