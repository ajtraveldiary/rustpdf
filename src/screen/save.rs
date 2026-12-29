//! Where the new file or folder goes, the button that makes it, and what became of it.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};

use super::job::{Job, Order, Saved, Work};
use crate::pdf::IfTaken;
use crate::pdf::output::{checked_name, file_name, free_path};
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};

const MAX_WARNINGS_HEIGHT: f32 = 84.0;

/// What a tool would make if its button were clicked now.
pub struct Plan {
    /// The ending of the file name, or nothing for a folder.
    pub ending: &'static str,
    /// The words on the button.
    pub action: String,
    /// Shown while it runs.
    pub busy: &'static str,
    pub ready: bool,
    /// Why the button can't be used, or what to look out for.
    pub hint: Option<(Color32, String)>,
}

#[derive(Default)]
pub struct SavePanel {
    name: String,
    folder: PathBuf,
    /// Whether the folder was chosen, rather than taken from the first file.
    folder_chosen: bool,
    /// A file that already has the wanted name, until it is decided what to do about it.
    taken: Option<PathBuf>,
    running: Option<Job>,
    outcome: Option<Result<Saved, String>>,
    /// Why Windows could not open or show a file.
    open_problem: Option<String>,
    /// Whether the text that was found is on the clipboard.
    copied: bool,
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
        self.copied = false;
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
    }

    pub fn note_open_problem(&mut self, path: &Path, opened: Result<(), opener::OpenError>) {
        self.open_problem =
            opened.err().map(|error| format!("Windows could not open {}: {error}", file_name(path)));
    }

    pub fn start(&mut self, ctx: &egui::Context, order: Order, work: Work) {
        self.work_changed();
        self.running = Some(Job::start(ctx.clone(), order, work));
    }

    /// Returns where to save, once the user has decided to.
    pub fn show(&mut self, ui: &mut egui::Ui, window: &eframe::Frame, plan: &Plan) -> Option<Order> {
        if let Some(job) = &self.running {
            show_progress(ui, job, plan.busy);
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
        let label = if plan.ending.is_empty() { "Save in a new folder" } else { "Save as" };
        let label = ui.colored_label(COLORS.muted, label);
        let field = theme::text_field(ui, &mut self.name, plan.ending, true).labelled_by(label.id);
        if field.changed() {
            self.taken = None;
        }
        self.folder_row(ui, window);

        let name = checked_name(&self.name, plan.ending);
        // The kind of output may have changed since the question came up.
        let taken = self.taken.clone().filter(|taken| name.as_deref() == Ok(file_name(taken).as_str()));
        let order = if let Some(taken) = taken {
            self.ask_about_taken(ui, taken, plan)
        } else {
            let ready = plan.ready && name.is_ok();
            let clicked = theme::primary_button(ui, &plan.action, ui.available_width(), ready).clicked();
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            match &name {
                Ok(name) if ready && (clicked || entered) => self.order(name),
                _ => None,
            }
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
    fn order(&mut self, name: &str) -> Option<Order> {
        let output = self.folder.join(name);
        if output.exists() {
            self.taken = Some(output);
            return None;
        }
        Some(Order { output, if_taken: IfTaken::Refuse })
    }

    fn ask_about_taken(&self, ui: &mut egui::Ui, taken: PathBuf, plan: &Plan) -> Option<Order> {
        let name = file_name(&taken);
        ui.add(egui::Label::new(format!("{name} is already in this folder.")).wrap());
        let is_file = !plan.ending.is_empty() && taken.is_file();
        ui.horizontal(|ui| {
            let width = ui.available_width();
            // A folder may hold other things, so it is never replaced.
            let width = if is_file { (width - ui.spacing().item_spacing.x) / 2.0 } else { width };
            if theme::primary_button(ui, "Keep both", width, plan.ready).clicked() {
                let output = free_path(&self.folder, &name, plan.ending);
                return Some(Order { output, if_taken: IfTaken::Refuse });
            }
            if is_file && theme::button(ui, "", "Replace", plan.ready).clicked() {
                return Some(Order { output: taken, if_taken: IfTaken::Replace });
            }
            None
        })
        .inner
    }

    fn copy_text(&mut self, ctx: &egui::Context) {
        if let Some(Ok(saved)) = &self.outcome
            && let Some(text) = &saved.done.text
        {
            ctx.copy_text(text.clone());
            self.copied = true;
        }
    }

    /// Offers what people do next with a new file.
    fn saved(&mut self, ui: &mut egui::Ui) {
        let Some(Ok(saved)) = &self.outcome else {
            return;
        };
        let path = saved.path.clone();
        let has_text = saved.done.text.as_ref().map(|text| !text.is_empty());
        ui.horizontal(|ui| {
            ui.colored_label(COLORS.success, egui::RichText::new(icon::DONE).font(theme::icons(18.0)));
            let text = format!("Saved {}", file_name(&path));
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
            if let Some(has_text) = has_text {
                let label = if self.copied { "Copied" } else { "Copy text" };
                if theme::button(ui, "", label, has_text).clicked() {
                    self.copy_text(ui.ctx());
                }
            } else if theme::button(ui, "", "Show in folder", true).clicked() {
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
    use eframe::egui::OutputCommand;
    use eframe::egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::super::job::Done;
    use super::*;

    fn after_saving(text: Option<&str>) -> Harness<'static, SavePanel> {
        let done = Done { text: text.map(str::to_string), ..Done::default() };
        let saved = Saved { path: PathBuf::from("scan.pdf"), done };
        let panel = SavePanel { outcome: Some(Ok(saved)), ..SavePanel::default() };
        let show = |ui: &mut egui::Ui, panel: &mut SavePanel| {
            theme::install(ui.ctx());
            panel.saved(ui);
        };
        Harness::new_ui_state(show, panel)
    }

    #[test]
    fn text_that_was_read_can_be_copied() {
        let mut window = after_saving(Some("വാടക കരാർ\nRent"));
        assert!(window.query_by_role_and_label(Role::Button, "Show in folder").is_none());

        window.get_by_role_and_label(Role::Button, "Copy text").click();
        let mut copied = Vec::new();
        for _ in 0..4 {
            window.step();
            copied.extend(window.output().platform_output.commands.clone());
        }

        let is_copy = |command: &OutputCommand| matches!(command, OutputCommand::CopyText(text) if text == "വാടക കരാർ\nRent");
        assert!(copied.iter().any(is_copy), "{copied:?}");
        assert!(window.query_by_role_and_label(Role::Button, "Copied").is_some());
    }

    #[test]
    fn there_is_nothing_to_copy_from_blank_pages() {
        let window = after_saving(Some(""));

        let button = window.get_by_role_and_label(Role::Button, "Copy text");

        assert!(button.accesskit_node().is_disabled());
    }

    #[test]
    fn other_tools_show_the_folder_instead() {
        let window = after_saving(None);

        assert!(window.query_by_role_and_label(Role::Button, "Show in folder").is_some());
        assert!(window.query_by_role_and_label(Role::Button, "Copy text").is_none());
    }
}
