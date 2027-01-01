//! Where the new file or folder goes, the button that makes it, and what became of it.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};

use super::job::{Job, Order, Saved, Work};
use crate::pdf::IfTaken;
use crate::pdf::output::{checked_name, file_name, free_path};
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};
use crate::tools::compress_pdf::{LEVELS, Level};

const MAX_WARNINGS_HEIGHT: f32 = 84.0;

/// The smaller files that the menu of the Export button offers.
pub struct Compressed {
    /// The ending of their names, or nothing for a folder.
    pub ending: &'static str,
    /// The words above them in the menu.
    pub heading: &'static str,
}

impl Compressed {
    pub const PDF: Self = Self { ending: ".pdf", heading: "Compressed" };
    /// Several PDFs in a folder.
    pub const PDFS: Self = Self { ending: "", ..Self::PDF };
}

/// What a tool would make if its button were clicked now.
pub struct Plan {
    /// The ending of the file name, or nothing for a folder.
    pub ending: &'static str,
    /// `None` leaves out the menu.
    pub compressed: Option<Compressed>,
    /// The words on the button.
    pub action: String,
    /// Shown while it runs.
    pub busy: &'static str,
    pub ready: bool,
    /// Why the button can't be used, or what to look out for.
    pub hint: Option<(Color32, String)>,
}

impl Plan {
    /// The file name for `typed`, or what is wrong with it.
    fn name_at(&self, typed: &str, level: Option<Level>) -> Result<String, &'static str> {
        let name = checked_name(typed, self.ending)?;
        // Not only the new ending: "scan.png" becomes "scan.jpg".
        let stem = name.strip_suffix(self.ending).unwrap_or(&name);
        checked_name(stem, self.ending_at(level))
    }

    fn ending_at(&self, level: Option<Level>) -> &'static str {
        match (&self.compressed, level) {
            (Some(compressed), Some(_)) => compressed.ending,
            _ => self.ending,
        }
    }
}

/// A file or folder that already has the wanted name.
#[derive(Clone)]
struct Taken {
    path: PathBuf,
    /// What the user was exporting when it came up.
    level: Option<Level>,
}

#[derive(Default)]
pub struct SavePanel {
    name: String,
    /// Whether the user typed the name, rather than that it was suggested.
    name_typed: bool,
    folder: PathBuf,
    /// Whether the folder was chosen, rather than taken from the first file.
    folder_chosen: bool,
    /// Set until it is decided what to do about it.
    taken: Option<Taken>,
    running: Option<Job>,
    is_compressing: bool,
    outcome: Option<Result<Saved, String>>,
    /// Why Windows could not open or show a file.
    open_problem: Option<String>,
}

impl SavePanel {
    pub fn named(name: &str) -> Self {
        Self { name: name.to_string(), ..Self::default() }
    }

    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// Takes in the result, once there is one. Returns whether something was just saved.
    pub fn update(&mut self, recent: &mut RecentFiles) -> bool {
        let Some(result) = self.running.as_ref().and_then(Job::result) else {
            return false;
        };
        self.running = None;
        if let Ok(saved) = &result {
            recent.add(saved.path.clone(), saved.done.summary.clone());
        }
        let is_saved = result.is_ok();
        self.outcome = match result {
            Ok(saved) => Some(Ok(saved)),
            Err(reason) => reason.map(Err),
        };
        is_saved
    }

    /// Forgets what was said about the work as it was before.
    pub fn work_changed(&mut self) {
        self.outcome = None;
        self.open_problem = None;
        self.taken = None;
    }

    /// Saves next to the originals, unless another folder was chosen.
    pub fn suggest_folder(&mut self, folder: &Path) {
        if !self.folder_chosen {
            self.folder = folder.to_path_buf();
        }
    }

    pub fn suggest_name(&mut self, name: String) {
        self.name = name;
        self.name_typed = false;
    }

    /// Like `suggest_name`, unless the user typed a name.
    pub fn propose_name(&mut self, name: String) {
        if !self.name_typed {
            self.name = name;
        }
    }

    /// The next name that is proposed is for other files, so it counts again.
    pub fn forget_typed_name(&mut self) {
        self.name_typed = false;
    }

    pub fn note_open_problem(&mut self, path: &Path, opened: Result<(), opener::OpenError>) {
        self.open_problem =
            opened.err().map(|error| format!("Windows could not open {}: {error}", file_name(path)));
    }

    pub fn start(&mut self, ctx: &egui::Context, order: Order, work: Work) {
        self.work_changed();
        self.is_compressing = order.level.is_some();
        self.running = Some(Job::start(ctx.clone(), order, work));
    }

    /// Returns where to save, once the user has decided to.
    pub fn show(&mut self, ui: &mut egui::Ui, window: &eframe::Frame, plan: &Plan) -> Option<Order> {
        if let Some(job) = &self.running {
            show_progress(ui, job, if self.is_compressing { "Compressing…" } else { plan.busy });
            return None;
        }
        let mut order = None;
        if matches!(self.outcome, Some(Ok(_))) {
            self.saved(ui);
        } else {
            order = self.form(ui, window, plan);
        }
        if let Some(problem) = &self.open_problem {
            ui.colored_label(COLORS.danger, problem);
        }
        order
    }

    fn form(&mut self, ui: &mut egui::Ui, window: &eframe::Frame, plan: &Plan) -> Option<Order> {
        if let Some(Err(message)) = &self.outcome {
            ui.colored_label(COLORS.danger, message);
        }
        let label = if plan.ending.is_empty() { "Export to a new folder" } else { "Export as" };
        let label = ui.colored_label(COLORS.muted, label);
        let field = theme::text_field(ui, &mut self.name, plan.ending, true).labelled_by(label.id);
        if field.changed() {
            self.name_typed = true;
            self.taken = None;
        }
        self.folder_row(ui, window);

        let name = checked_name(&self.name, plan.ending);
        // The kind of output may have changed since the question came up.
        let taken = self.taken.clone().filter(|taken| {
            let name = plan.name_at(&self.name, taken.level);
            name.as_deref() == Ok(file_name(&taken.path).as_str())
        });
        let order = if let Some(taken) = taken {
            self.ask_about_taken(ui, taken, plan)
        } else {
            let ready = plan.ready && name.is_ok();
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let quick = entered.then_some(None);
            export_button(ui, plan, ready)
                .or(quick)
                .filter(|_| ready)
                .and_then(|level| self.order(plan, level))
        };
        match (&plan.hint, name) {
            (Some((color, hint)), _) => drop(ui.colored_label(*color, hint)),
            (None, Err(problem)) => drop(ui.colored_label(COLORS.danger, problem)),
            (None, Ok(_)) => {}
        }
        order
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
    fn order(&mut self, plan: &Plan, level: Option<Level>) -> Option<Order> {
        let name = plan.name_at(&self.name, level).ok()?;
        let output = self.folder.join(name);
        if output.exists() {
            self.taken = Some(Taken { path: output, level });
            return None;
        }
        Some(Order { output, if_taken: IfTaken::Refuse, level })
    }

    fn ask_about_taken(&self, ui: &mut egui::Ui, taken: Taken, plan: &Plan) -> Option<Order> {
        let Taken { path: taken, level } = taken;
        let ending = plan.ending_at(level);
        let name = file_name(&taken);
        ui.add(egui::Label::new(format!("{name} is already in this folder.")).wrap());
        let is_file = !ending.is_empty() && taken.is_file();
        ui.horizontal(|ui| {
            let width = ui.available_width();
            // A folder may hold other things, so it is never replaced.
            let width = if is_file { (width - ui.spacing().item_spacing.x) / 2.0 } else { width };
            if theme::primary_button(ui, "Keep both", width, plan.ready).clicked() {
                let output = free_path(&self.folder, &name, ending);
                return Some(Order { output, if_taken: IfTaken::Refuse, level });
            }
            if is_file && theme::button(ui, "", "Replace", plan.ready).clicked() {
                return Some(Order { output: taken, if_taken: IfTaken::Replace, level });
            }
            None
        })
        .inner
    }

    /// Offers what people do next with a new file.
    fn saved(&mut self, ui: &mut egui::Ui) {
        let Some(Ok(saved)) = &self.outcome else {
            return;
        };
        let path = saved.path.clone();
        ui.horizontal(|ui| {
            ui.colored_label(COLORS.success, egui::RichText::new(icon::DONE).font(theme::icons(18.0)));
            let text = format!("Exported {}", file_name(&path));
            ui.add(egui::Label::new(theme::strong(text, 15.0)).wrap())
                .on_hover_text(path.display().to_string());
        });
        if let Some(note) = &saved.done.note {
            ui.label(note);
        }
        if !saved.done.warnings.is_empty() {
            egui::ScrollArea::vertical().max_height(MAX_WARNINGS_HEIGHT).show(ui, |ui| {
                for warning in &saved.done.warnings {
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
                self.work_changed();
            }
        });
    }
}

/// Returns what was chosen: a level to compress to, or `None` inside for a quick export in full quality.
fn export_button(ui: &mut egui::Ui, plan: &Plan, enabled: bool) -> Option<Option<Level>> {
    let width = ui.available_width();
    let Some(compressed) = &plan.compressed else {
        return theme::primary_button(ui, &plan.action, width, enabled).clicked().then_some(None);
    };
    let (button, chosen) =
        theme::split_button(ui, &plan.action, "More ways to export", width, enabled, |ui| {
            let mut chosen = None;
            if theme::menu_item(ui, "Quick export", "Same size and quality").clicked() {
                chosen = Some(None);
            }
            ui.separator();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(theme::MENU_PADDING);
                ui.colored_label(COLORS.muted, egui::RichText::new(compressed.heading).small());
            });
            for (level, title, detail) in LEVELS {
                if theme::menu_item(ui, title, detail).clicked() {
                    chosen = Some(Some(level));
                }
            }
            chosen
        });
    if button.clicked() { Some(None) } else { chosen.flatten() }
}

/// Only work that counts its steps can be stopped halfway; the rest is over in a moment.
fn show_progress(ui: &mut egui::Ui, job: &Job, busy: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(busy);
        if let Some((done, total)) = job.progress.counts() {
            ui.colored_label(COLORS.muted, format!("{done} of {total}"));
        }
    });
    if let Some((done, total)) = job.progress.counts() {
        ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_height(6.0).fill(COLORS.accent));
        let stopping = job.progress.check().is_err();
        if theme::text_button(ui, if stopping { "Stopping…" } else { "Cancel" }, !stopping).clicked() {
            job.progress.cancel();
        }
    }
}

/// Belongs to the app window, so it stays in front of it.
fn pick_folder(window: &eframe::Frame, current: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new().set_directory(current).set_parent(window).pick_folder()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compressed_image_has_only_its_own_ending() {
        let plan = Plan {
            ending: ".png",
            compressed: Some(Compressed { ending: ".jpg", heading: "" }),
            action: String::new(),
            busy: "",
            ready: true,
            hint: None,
        };

        assert_eq!(plan.name_at("scan.png", None).as_deref(), Ok("scan.png"));
        assert_eq!(plan.name_at("scan.png", Some(Level::Small)).as_deref(), Ok("scan.jpg"));
        assert_eq!(plan.name_at("scan", Some(Level::Small)).as_deref(), Ok("scan.jpg"));
    }
}
