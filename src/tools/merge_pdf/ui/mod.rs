//! The Merge PDF screen: the PDFs in a grid, and beside it the selected one and where to save.

mod cells;
mod grid;
mod job;
mod paper;
mod preview;
mod save;
mod viewer;

use std::path::PathBuf;

use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers};

use self::grid::{Action, Grid};
use self::preview::Preview;
use self::save::{Contents, SavePanel};
use self::viewer::Viewer;
use super::files::{FileList, is_pdf};
use super::previews::Previews;
use super::render::OpenProblem;
use crate::drop_hint;
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};
use crate::tools::Tool;

const CARD_WIDTHS: std::ops::RangeInclusive<f32> = 120.0..=320.0;
const DEFAULT_CARD_WIDTH: f32 = 150.0;
const MARGIN: i8 = 24;
const SIDE_WIDTH: f32 = 320.0;
const NARROW_SIDE_WIDTH: f32 = 272.0;
/// Below this width the side panel gets narrower, to leave room for the grid.
const NARROW_SCREEN: f32 = 860.0;
/// The slider is left out when the heading has less room than this. Ctrl+scroll still works.
const SLIDER_NEEDS: f32 = 560.0;
const ADD_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const UNDO_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);

pub struct MergePdfTool {
    list: FileList,
    /// Made when the tool is first shown, because it needs the window.
    previews: Option<Previews>,
    grid: Grid,
    preview: Preview,
    viewer: Option<Viewer>,
    save: SavePanel,
    card_width: f32,
    /// Added files that were left out because they are not PDFs.
    skipped: usize,
}

impl Default for MergePdfTool {
    fn default() -> Self {
        Self {
            list: FileList::default(),
            previews: None,
            grid: Grid::default(),
            preview: Preview::default(),
            viewer: None,
            save: SavePanel::default(),
            card_width: DEFAULT_CARD_WIDTH,
            skipped: 0,
        }
    }
}

impl Tool for MergePdfTool {
    fn name(&self) -> &'static str {
        "Merge PDF"
    }

    fn description(&self) -> &'static str {
        "Join PDFs into one"
    }

    fn icon(&self) -> &'static str {
        icon::DOCUMENTS
    }

    fn color(&self) -> Color32 {
        COLORS.accent
    }

    fn drop_text(&self, count: usize) -> String {
        match count {
            _ if self.save.is_merging() => "Wait for the merge to finish".to_string(),
            1 => "Drop to add it".to_string(),
            _ => format!("Drop to add {count} files"),
        }
    }

    fn update(&mut self, recent: &mut RecentFiles) {
        self.save.update(recent);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        self.previews.get_or_insert_with(|| Previews::new(ui.ctx())).update(ui.ctx());
        if !self.save.is_merging() {
            self.accept_dropped_files(ui);
            // Inside a PDF the list is out of sight, so nothing should change it unseen.
            if self.viewer.is_none() {
                self.shortcuts(ui, window);
            }
        }
        if !self.look_inside(ui) {
            self.overview(ui, window);
        }
        drop_hint::paint(ui, |count| self.drop_text(count));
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
            self.preview.select(viewer.file, viewer.page);
            self.grid.focus(viewer.file);
            self.viewer = None;
            ui.ctx().request_repaint();
        }
        true
    }

    fn overview(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let frame = egui::Frame::new().fill(COLORS.surface);
        let empty = self.list.files().is_empty();
        if !empty {
            let width = if ui.available_width() < NARROW_SCREEN { NARROW_SIDE_WIDTH } else { SIDE_WIDTH };
            egui::Panel::right("merge_side")
                .exact_size(width)
                .resizable(false)
                .frame(frame.inner_margin(20.0))
                .show(ui, |ui| self.side(ui, window));
        }
        egui::Panel::top("merge_heading")
            .show_separator_line(false)
            .frame(frame.inner_margin(egui::Margin::symmetric(MARGIN, 18)))
            .show(ui, |ui| self.heading(ui, window));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if empty {
                self.invitation(ui, window);
            } else {
                self.grid(ui);
            }
        });
    }

    fn heading(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let editable = !self.save.is_merging();
        let count = self.list.files().len();
        ui.horizontal(|ui| {
            ui.set_height(theme::BUTTON_HEIGHT);
            let room = ui.available_width();
            ui.heading("Merge PDF");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if count > 0 {
                    if theme::button(ui, icon::ADD, "Add PDFs", editable).clicked() {
                        self.pick_files(window);
                    }
                    ui.add_space(8.0);
                    if theme::icon_button(ui, icon::CLEAR, "Remove all from the list", editable).clicked() {
                        self.change(FileList::clear);
                    }
                    if theme::icon_button(ui, icon::SORT, "Sort by name", editable && count > 1).clicked() {
                        self.change(FileList::sort_by_name);
                    }
                }
                let can_undo = editable && self.list.can_undo();
                if (count > 0 || can_undo)
                    && theme::icon_button(ui, icon::UNDO, "Undo (Ctrl+Z)", can_undo).clicked()
                {
                    self.change(FileList::undo);
                }
                if count > 0 && room > SLIDER_NEEDS {
                    ui.add_space(8.0);
                    theme::slider(ui, &mut self.card_width, CARD_WIDTHS)
                        .on_hover_text("Page size (Ctrl+scroll)");
                }
            });
        });
        if self.skipped > 0 {
            let files = if self.skipped == 1 { "1 file" } else { &format!("{} files", self.skipped) };
            ui.colored_label(COLORS.warning, format!("Left out {files}: only PDFs can be merged."));
        }
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let Some(previews) = &mut self.previews else {
            return;
        };
        if ui.rect_contains_pointer(ui.max_rect()) {
            let zoom = ui.input(|input| input.zoom_delta());
            self.card_width = (self.card_width * zoom).clamp(*CARD_WIDTHS.start(), *CARD_WIDTHS.end());
        }
        let editable = !self.save.is_merging();
        let selected = self.preview.selected();
        match self.grid.show(ui, self.list.files(), previews, self.card_width, selected, editable) {
            Some(Action::Select { file, page }) => {
                self.preview.select(file, page);
                ui.ctx().request_repaint();
            }
            Some(Action::Look { file, page }) => self.viewer = Some(Viewer::new(file, page)),
            Some(Action::ShowInFolder(path)) => self.save.note_open_problem(&path, opener::reveal(&path)),
            Some(Action::Move { file, to }) => self.change(|list| list.move_to(file, to)),
            Some(Action::Remove(file)) => self.change(|list| list.remove(file)),
            None => {}
        }
    }

    /// The selected PDF on top, and saving at the bottom.
    fn side(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let contents = self.contents();
        egui::Panel::bottom("merge_save")
            .frame(egui::Frame::new().inner_margin(egui::Margin { top: 16, ..Default::default() }))
            .show(ui, |ui| self.save.show(ui, window, self.list.files(), &contents));
        let frame = egui::Frame::new().inner_margin(egui::Margin { bottom: 16, ..Default::default() });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let Some(previews) = &mut self.previews else {
                return;
            };
            if let Some((file, page)) = self.preview.show(ui, self.list.files(), previews) {
                self.viewer = Some(Viewer::new(file, page));
            }
        });
    }

    fn invitation(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.5 - 150.0).max(16.0));
            ui.label(egui::RichText::new(icon::DOCUMENTS).font(theme::icons(56.0)).color(COLORS.accent));
            ui.add_space(16.0);
            ui.label(egui::RichText::new("Drop PDFs here").size(22.0));
            ui.weak("Drag them into order, then merge. Text stays selectable.");
            ui.add_space(16.0);
            if theme::primary_button(ui, "Add PDFs", 0.0, true).clicked() {
                self.pick_files(window);
            }
        });
    }

    fn contents(&mut self) -> Contents {
        let files = self.list.files();
        let Some(previews) = &mut self.previews else {
            return Contents { pages: None, unopened: 0 };
        };
        let counts: Vec<_> = files.iter().filter_map(|file| previews.page_count(file)).collect();
        let unopened = counts.iter().filter(|count| count.is_err()).count();
        let all_read = counts.len() == files.len() && unopened == 0;
        Contents { pages: all_read.then(|| counts.into_iter().flatten().sum()), unopened }
    }

    fn shortcuts(&mut self, ui: &egui::Ui, window: &eframe::Frame) {
        if ui.input_mut(|input| input.consume_shortcut(&ADD_SHORTCUT)) {
            self.pick_files(window);
        }
        // While a name is being typed, Ctrl+Z belongs to the text.
        let elsewhere = ui.input(|input| input.modifiers.shift) || ui.ctx().text_edit_focused();
        if self.list.can_undo() && !elsewhere && ui.input_mut(|input| input.consume_shortcut(&UNDO_SHORTCUT))
        {
            self.change(FileList::undo);
        }
    }

    /// Changes the list. What was said about the previous one no longer applies.
    fn change(&mut self, change: impl FnOnce(&mut FileList)) {
        let was_empty = self.list.files().is_empty();
        let place = self.preview.selected().and_then(|file| self.list.position(file)).unwrap_or(0);
        change(&mut self.list);
        self.preview.follow(self.list.files(), place);
        self.save.list_changed();
        self.skipped = 0;
        let first_folder = self.list.files().first().and_then(|file| file.path.parent());
        if let Some(folder) = first_folder.filter(|_| was_empty) {
            self.save.suggest_folder(folder);
        }
    }

    fn accept_dropped_files(&mut self, ui: &egui::Ui) {
        let dropped: Vec<PathBuf> =
            ui.input(|input| input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
    }

    fn pick_files(&mut self, window: &eframe::Frame) {
        // Belongs to the app window, so it stays in front of it.
        let dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_parent(window);
        if let Some(paths) = dialog.pick_files() {
            self.add_files(paths);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (pdfs, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_pdf(path));
        self.change(|list| list.add(pdfs));
        self.skipped = others.len();
    }
}

fn page_count_text(count: usize) -> String {
    if count == 1 { "1 page".to_string() } else { format!("{count} pages") }
}

fn count_text(count: Option<Result<usize, OpenProblem>>) -> String {
    match count {
        None => "Reading…".to_string(),
        Some(Ok(count)) => page_count_text(count),
        Some(Err(OpenProblem::Locked)) => "Locked".to_string(),
        Some(Err(OpenProblem::Unreadable)) => "Damaged or missing".to_string(),
    }
}

/// The icon and words for a PDF without pages to show.
fn problem_text(problem: OpenProblem) -> (&'static str, &'static str) {
    match problem {
        OpenProblem::Locked => (icon::LOCK, "Needs a password"),
        OpenProblem::Unreadable => (icon::WARNING, "Can't be opened"),
    }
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
