//! A screen that joins files into one PDF: the files in a grid, and beside it the selected one and where to
//! save.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};

use super::export::compressed;
use super::files::{FileId, FileList, InputFile};
use super::grid::{Action, Contents, Grid, Mode};
use super::job::Work;
use super::preview::Preview;
use super::previews::Previews;
use super::save::{Compressed, Plan, SavePanel};
use super::viewer::Viewer;
use super::{
    CARD_WIDTHS, DEFAULT_CARD_WIDTH, LABEL_NEEDS, MARGIN, OPEN_SHORTCUT, SLIDER_NEEDS, dropped_files,
    invitation, side_width, undo_pressed, zoom_cards,
};
use crate::drop_hint;
use crate::pdf::{PageChoice, Turn};
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};
use crate::tools::Tool;

/// The words that differ between tools.
pub struct Words {
    pub name: &'static str,
    pub description: &'static str,
    /// "Add PDFs"
    pub add: &'static str,
    /// "Drop PDFs here"
    pub invitation: &'static str,
    pub hint: &'static str,
    /// "only PDFs can be merged"
    pub only: &'static str,
    /// "PDF" and "PDFs"
    pub one: &'static str,
    pub many: &'static str,
    pub busy: &'static str,
    /// What the new file is called unless the user types something else.
    pub file_name: &'static str,
    /// The endings of the files it takes, for the dialog that picks some.
    pub endings: &'static [&'static str],
}

/// What makes one joining tool different from another.
pub trait JoinTask: Default + 'static {
    const WORDS: Words;
    const ICON: &'static str;
    const COLOR: Color32;
    const MIN_FILES: usize;

    fn accepts(path: &Path) -> bool;
    /// The words on the button. `pages` is known once every file has been read.
    fn action(&self, files: usize, pages: Option<usize>) -> String;
    /// Draws the choices the tool offers. Returns whether one was changed.
    fn options(&mut self, _ui: &mut egui::Ui, _enabled: bool) -> bool {
        false
    }
    fn work(&self, files: Vec<PathBuf>) -> Work;
}

pub struct JoinScreen<T> {
    task: T,
    list: FileList,
    /// Made when the tool is first shown, because it needs the window.
    previews: Option<Previews>,
    grid: Grid<FileId>,
    preview: Preview,
    viewer: Option<Viewer>,
    save: SavePanel,
    card_width: f32,
    /// Added files that were left out because the tool can't use them.
    skipped: usize,
}

impl<T: JoinTask> Default for JoinScreen<T> {
    fn default() -> Self {
        Self {
            task: T::default(),
            list: FileList::default(),
            previews: None,
            grid: Grid::default(),
            preview: Preview::default(),
            viewer: None,
            save: SavePanel::named(T::WORDS.file_name),
            card_width: DEFAULT_CARD_WIDTH,
            skipped: 0,
        }
    }
}

impl<T: JoinTask> Tool for JoinScreen<T> {
    fn name(&self) -> &'static str {
        T::WORDS.name
    }

    fn description(&self) -> &'static str {
        T::WORDS.description
    }

    fn icon(&self) -> &'static str {
        T::ICON
    }

    fn color(&self) -> Color32 {
        T::COLOR
    }

    fn accepts(&self, path: &Path) -> bool {
        T::accepts(path)
    }

    fn drop_text(&self, count: usize) -> String {
        match count {
            _ if self.save.is_busy() => "Wait until this is finished".to_string(),
            1 => "Drop to add it".to_string(),
            _ => format!("Drop to add {count} files"),
        }
    }

    fn update(&mut self, recent: &mut RecentFiles) {
        self.save.update(recent);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        self.previews.get_or_insert_with(|| Previews::new(ui.ctx())).update(ui.ctx());
        if !self.save.is_busy() {
            let dropped = dropped_files(ui);
            if !dropped.is_empty() {
                self.add_files(dropped);
            }
            // Inside a file the list is out of sight, so nothing should change it unseen.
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

impl<T: JoinTask> JoinScreen<T> {
    /// Shows the open file. Returns `false` if none is open.
    fn look_inside(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(viewer), Some(previews)) = (&mut self.viewer, &mut self.previews) else {
            return false;
        };
        let file = self.list.files().iter().find(|file| file.id == viewer.file);
        let open = file.is_some_and(|file| {
            let count = previews.page_count(file).and_then(Result::ok).unwrap_or(1);
            let pages: Vec<PageChoice> =
                (0..count).map(|page| PageChoice { page, turn: Turn::default() }).collect();
            viewer.show(ui, file, &pages, previews)
        });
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
            egui::Panel::right("side")
                .exact_size(side_width(ui))
                .resizable(false)
                .frame(frame.inner_margin(20.0))
                .show(ui, |ui| self.side(ui, window));
        }
        egui::Panel::top("heading")
            .show_separator_line(false)
            .frame(frame.inner_margin(egui::Margin::symmetric(MARGIN, 18)))
            .show(ui, |ui| self.heading(ui, window));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if !empty {
                self.grid(ui);
            } else if invitation(ui, (T::ICON, T::COLOR), T::WORDS.invitation, T::WORDS.hint, T::WORDS.add) {
                self.pick_files(window);
            }
        });
    }

    fn heading(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let editable = !self.save.is_busy();
        let count = self.list.files().len();
        ui.horizontal(|ui| {
            ui.set_height(theme::BUTTON_HEIGHT);
            let room = ui.available_width();
            ui.heading(T::WORDS.name);
            let has_room = ui.available_width() > LABEL_NEEDS;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if count > 0 {
                    let add = if has_room { T::WORDS.add } else { "Add" };
                    if theme::button(ui, icon::ADD, add, editable).clicked() {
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
            ui.colored_label(COLORS.warning, format!("Left out {files}: {}.", T::WORDS.only));
        }
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let Some(previews) = &mut self.previews else {
            return;
        };
        zoom_cards(ui, &mut self.card_width);
        let selected = self.preview.selected();
        let contents = Contents {
            cards: self.list.files(),
            card_width: self.card_width,
            mode: Mode::Arrange,
            editable: !self.save.is_busy(),
            is_marked: &|file| selected == Some(file),
            note: &|_| String::new(),
        };
        match self.grid.show(ui, &contents, previews) {
            Some(Action::Select { card, page }) => {
                self.preview.select(card, page);
                ui.ctx().request_repaint();
            }
            Some(Action::Look { card, page }) => self.viewer = Some(Viewer::new(card, page)),
            Some(Action::ShowInFolder(path)) => self.save.note_open_problem(&path, opener::reveal(&path)),
            Some(Action::Move { card, to }) => self.change(|list| list.move_to(card, to)),
            Some(Action::Remove(card)) => self.change(|list| list.remove(card)),
            // Only offered for single pages.
            Some(Action::TurnRight(_) | Action::TurnLeft(_)) | None => {}
        }
    }

    /// The selected file on top, and saving at the bottom.
    fn side(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let plan = self.plan();
        egui::Panel::bottom("save")
            .frame(egui::Frame::new().inner_margin(egui::Margin { top: 16, ..Default::default() }))
            .show(ui, |ui| {
                if self.task.options(ui, !self.save.is_busy()) {
                    self.save.work_changed();
                }
                if let Some(order) = self.save.show(ui, window, &plan) {
                    let files: Vec<PathBuf> =
                        self.list.files().iter().map(|file| file.path.clone()).collect();
                    let work = self.task.work(files.clone());
                    let work = match order.level {
                        Some(level) => compressed(work, level, files),
                        None => work,
                    };
                    self.save.start(ui.ctx(), order, work);
                }
            });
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

    fn plan(&mut self) -> Plan {
        let files: &[InputFile] = self.list.files();
        let counts: Vec<_> = match &mut self.previews {
            Some(previews) => files.iter().filter_map(|file| previews.page_count(file)).collect(),
            None => Vec::new(),
        };
        let unopened = counts.iter().filter(|count| count.is_err()).count();
        let all_read = counts.len() == files.len() && unopened == 0;
        let pages = all_read.then(|| counts.into_iter().flatten().sum());
        let ready = files.len() >= T::MIN_FILES;
        let hint = match unopened {
            _ if !ready => Some((COLORS.muted, format!("Add at least two {} to merge.", T::WORDS.many))),
            0 => None,
            1 => Some((COLORS.warning, format!("1 {} can't be opened.", T::WORDS.one))),
            _ => Some((COLORS.warning, format!("{unopened} {} can't be opened.", T::WORDS.many))),
        };
        let action = self.task.action(files.len(), pages);
        let compressed = Some(Compressed::PDF);
        Plan { ending: ".pdf", compressed, action, busy: T::WORDS.busy, ready, hint }
    }

    fn shortcuts(&mut self, ui: &egui::Ui, window: &eframe::Frame) {
        if ui.input_mut(|input| input.consume_shortcut(&OPEN_SHORTCUT)) {
            self.pick_files(window);
        }
        if self.list.can_undo() && undo_pressed(ui) {
            self.change(FileList::undo);
        }
    }

    /// Changes the list. What was said about the previous one no longer applies.
    fn change(&mut self, change: impl FnOnce(&mut FileList)) {
        let was_empty = self.list.files().is_empty();
        let place = self.preview.selected().and_then(|file| self.list.position(file)).unwrap_or(0);
        change(&mut self.list);
        self.preview.follow(self.list.files(), place);
        self.save.work_changed();
        self.skipped = 0;
        let first_folder = self.list.files().first().and_then(|file| file.path.parent());
        if let Some(folder) = first_folder.filter(|_| was_empty) {
            self.save.suggest_folder(folder);
        }
    }

    fn pick_files(&mut self, window: &eframe::Frame) {
        // Belongs to the app window, so it stays in front of it.
        let dialog = rfd::FileDialog::new().add_filter(T::WORDS.many, T::WORDS.endings).set_parent(window);
        if let Some(paths) = dialog.pick_files() {
            self.add_files(paths);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (usable, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| T::accepts(path));
        self.change(|list| list.add(usable));
        self.skipped = others.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::merge_pdf::MergePdfTool;

    #[test]
    fn only_adds_pdfs_and_counts_the_rest() {
        let mut tool = MergePdfTool::default();

        tool.add_files(["one.pdf", "notes.txt", "TWO.PDF"].map(PathBuf::from).to_vec());

        let names: Vec<_> = tool.list.files().iter().map(InputFile::name).collect();
        assert_eq!(names, ["one.pdf", "TWO.PDF"]);
        assert_eq!(tool.skipped, 1);
    }
}
