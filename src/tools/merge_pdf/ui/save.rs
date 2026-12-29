//! Where the merged PDF goes, the button that makes it, and what became of it.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::job::{MergeJob, Saved};
use super::page_count_text;
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};
use crate::tools::merge_pdf::IfTaken;
use crate::tools::merge_pdf::files::{PdfFile, file_name};
use crate::tools::merge_pdf::output::{free_path, pdf_name};

const DEFAULT_NAME: &str = "merged";
const MIN_FILES: usize = 2;
const MAX_WARNINGS_HEIGHT: f32 = 84.0;

/// What is known about the PDFs in the list.
pub struct Contents {
    /// The number of pages in all of them, once every file has been read.
    pub pages: Option<usize>,
    pub unopened: usize,
}

pub struct SavePanel {
    name: String,
    folder: PathBuf,
    /// Whether the folder was chosen, rather than taken from the first PDF.
    folder_chosen: bool,
    /// A file that already has the wanted name, until it is decided what to do about it.
    taken: Option<PathBuf>,
    running: Option<MergeJob>,
    outcome: Option<Result<Saved, String>>,
    /// Why Windows could not open or show a file.
    open_problem: Option<String>,
}

impl Default for SavePanel {
    fn default() -> Self {
        Self {
            name: DEFAULT_NAME.to_string(),
            folder: PathBuf::new(),
            folder_chosen: false,
            taken: None,
            running: None,
            outcome: None,
            open_problem: None,
        }
    }
}

impl SavePanel {
    pub fn is_merging(&self) -> bool {
        self.running.is_some()
    }

    /// Takes in the result of a merge, once there is one.
    pub fn update(&mut self, recent: &mut RecentFiles) {
        let Some(result) = self.running.as_ref().and_then(MergeJob::result) else {
            return;
        };
        self.running = None;
        if let Ok(saved) = &result {
            let pages = page_count_text(saved.report.page_count);
            recent.add(saved.path.clone(), format!("{} PDFs, {pages}", saved.file_count));
        }
        self.outcome = Some(result);
    }

    /// Forgets what was said about the list as it was before.
    pub fn list_changed(&mut self) {
        self.outcome = None;
        self.open_problem = None;
        self.taken = None;
    }

    /// Saves next to the PDFs, unless another folder was chosen.
    pub fn suggest_folder(&mut self, folder: &Path) {
        if !self.folder_chosen {
            self.folder = folder.to_path_buf();
        }
    }

    pub fn note_open_problem(&mut self, path: &Path, opened: Result<(), opener::OpenError>) {
        self.open_problem =
            opened.err().map(|error| format!("Windows could not open {}: {error}", file_name(path)));
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        window: &eframe::Frame,
        files: &[PdfFile],
        contents: &Contents,
    ) {
        if self.is_merging() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Merging…");
            });
            return;
        }
        if matches!(self.outcome, Some(Ok(_))) {
            self.saved(ui);
        } else {
            self.form(ui, window, files, contents);
        }
        if let Some(problem) = &self.open_problem {
            ui.colored_label(COLORS.danger, problem);
        }
    }

    fn form(&mut self, ui: &mut egui::Ui, window: &eframe::Frame, files: &[PdfFile], contents: &Contents) {
        if let Some(Err(message)) = &self.outcome {
            ui.colored_label(COLORS.danger, message);
        }
        let label = ui.colored_label(COLORS.muted, "Save as");
        let field = theme::text_field(ui, &mut self.name, ".pdf", true).labelled_by(label.id);
        if field.changed() {
            self.taken = None;
        }
        self.folder_row(ui, window);

        let name = pdf_name(&self.name);
        let ready = files.len() >= MIN_FILES && name.is_ok();
        if let Some(taken) = self.taken.clone() {
            self.ask_about_taken(ui, files, taken);
        } else {
            let label = match contents.pages {
                Some(pages) if files.len() >= MIN_FILES => format!("Merge {}", page_count_text(pages)),
                _ => "Merge PDFs".to_string(),
            };
            let clicked = theme::primary_button(ui, &label, ui.available_width(), ready).clicked();
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if let Ok(name) = &name
                && ready
                && (clicked || entered)
            {
                self.merge_as(ui.ctx(), files, name);
            }
        }
        if files.len() < MIN_FILES {
            ui.colored_label(COLORS.muted, "Add at least two PDFs to merge.");
        } else if let Err(problem) = name {
            ui.colored_label(COLORS.danger, problem);
        } else if contents.unopened > 0 {
            let text = match contents.unopened {
                1 => "1 PDF can't be opened.".to_string(),
                unopened => format!("{unopened} PDFs can't be opened."),
            };
            ui.colored_label(COLORS.warning, text);
        }
    }

    fn folder_row(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let size = egui::vec2(ui.available_width(), theme::BUTTON_HEIGHT);
        ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::text_button(ui, "Change", true).on_hover_text("Choose another folder").clicked()
                && let Some(folder) = pick_folder(window, &self.folder)
            {
                self.folder = folder;
                self.folder_chosen = true;
                self.taken = None;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.colored_label(COLORS.muted, egui::RichText::new(icon::FOLDER).font(theme::icons(18.0)));
                ui.add(egui::Label::new(file_name(&self.folder)).truncate())
                    .on_hover_text(self.folder.display().to_string());
            });
        });
    }

    /// Nothing is replaced without asking.
    fn merge_as(&mut self, ctx: &egui::Context, files: &[PdfFile], name: &str) {
        let output = self.folder.join(name);
        if output.exists() {
            self.taken = Some(output);
        } else {
            self.start(ctx, files, output, IfTaken::Refuse);
        }
    }

    fn ask_about_taken(&mut self, ui: &mut egui::Ui, files: &[PdfFile], taken: PathBuf) {
        let name = file_name(&taken);
        ui.add(egui::Label::new(format!("{name} is already in this folder.")).wrap());
        ui.horizontal(|ui| {
            let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            if theme::primary_button(ui, "Keep both", half, true).clicked() {
                self.start(ui.ctx(), files, free_path(&self.folder, &name), IfTaken::Refuse);
            }
            if theme::button(ui, "", "Replace", true).clicked() {
                self.start(ui.ctx(), files, taken, IfTaken::Replace);
            }
        });
    }

    fn start(&mut self, ctx: &egui::Context, files: &[PdfFile], output: PathBuf, if_taken: IfTaken) {
        self.list_changed();
        let files = files.iter().map(|file| file.path.clone()).collect();
        self.running = Some(MergeJob::start(ctx.clone(), files, output, if_taken));
    }

    /// Offers what people do next with a merged PDF.
    fn saved(&mut self, ui: &mut egui::Ui) {
        let Some(Ok(saved)) = &self.outcome else {
            return;
        };
        let path = saved.path.clone();
        ui.horizontal(|ui| {
            ui.colored_label(COLORS.success, egui::RichText::new(icon::DONE).font(theme::icons(18.0)));
            let text = format!("Saved {}", file_name(&path));
            ui.add(egui::Label::new(theme::strong(text, 15.0)).wrap())
                .on_hover_text(path.display().to_string());
        });
        if !saved.report.warnings.is_empty() {
            egui::ScrollArea::vertical().max_height(MAX_WARNINGS_HEIGHT).show(ui, |ui| {
                for warning in &saved.report.warnings {
                    ui.colored_label(COLORS.warning, warning);
                }
            });
        }
        ui.add_space(4.0);
        let size = egui::vec2(ui.available_width(), theme::FIELD_HEIGHT);
        ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::button(ui, "", "Show in folder", true).clicked() {
                self.note_open_problem(&path, opener::reveal(&path));
            }
            if theme::primary_button(ui, "Open", ui.available_width(), true).clicked() {
                self.note_open_problem(&path, opener::open(&path));
            }
        });
        ui.vertical_centered(|ui| {
            if theme::text_button(ui, "Keep editing", true).clicked() {
                self.list_changed();
            }
        });
    }
}

/// Belongs to the app window, so it stays in front of it.
fn pick_folder(window: &eframe::Frame, current: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_directory(current).set_parent(window).pick_folder()
}
