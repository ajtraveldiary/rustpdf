//! Merges, splits and rearranges PDFs: pages of one or several, in any order, in one new PDF or in equal parts.

use std::path::Path;

use eframe::egui::{self, Color32};

use crate::drop_hint;
use crate::pdf::render::is_pdf;
use crate::pdf::{Assembled, assemble, assemble_every, check_output_is_not_an_input};
use crate::recent::RecentFiles;
use crate::screen::desk::{Desk, DeskCard, DeskView, Heading};
use crate::screen::job::{Done, Work};
use crate::screen::picker::{Choice, PagePicker};
use crate::screen::save::{Compressed, Plan, SavePanel};
use crate::screen::{MARGIN, invitation, page_count_text, side_width};
use crate::theme::{self, COLORS, Stepper, icon, tool_color};
use crate::tools::Tool;

const NAME: &str = "Organize PDF";
const LOOK: (&str, Color32) = (icon::PAGES, tool_color::BLUE);
const SIZE_STEPPER: Stepper =
    Stepper { label: "Pages in each PDF", less: "Fewer pages", more: "More pages", step: 1, speed: 0.05 };

pub struct OrganizePdfTool {
    view: DeskView,
    picker: PagePicker,
    into_parts: bool,
    /// Pages in each part.
    size: usize,
}

impl Default for OrganizePdfTool {
    fn default() -> Self {
        Self {
            view: DeskView::new(SavePanel::default(), true),
            picker: PagePicker::for_exceptions(),
            into_parts: false,
            size: 1,
        }
    }
}

impl Tool for OrganizePdfTool {
    fn name(&self) -> &'static str {
        NAME
    }

    fn description(&self) -> &'static str {
        "Merge, split, rearrange"
    }

    fn icon(&self) -> &'static str {
        LOOK.0
    }

    fn color(&self) -> Color32 {
        LOOK.1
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
        self.view.save.update(recent);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        if self.view.begin(ui, window) {
            self.overview(ui, window);
        }
        drop_hint::paint(ui, |count| self.drop_text(count));
    }
}

impl OrganizePdfTool {
    fn overview(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let frame = egui::Frame::new().fill(COLORS.surface);
        let is_empty = self.view.desk().cards().is_empty();
        if is_empty {
            // The next PDF starts afresh.
            self.picker = PagePicker::for_exceptions();
            (self.into_parts, self.size) = (false, 1);
        }
        if !is_empty || self.view.save.is_busy() {
            egui::Panel::right("side")
                .exact_size(side_width(ui))
                .resizable(false)
                .frame(frame.inner_margin(20.0))
                .show(ui, |ui| self.side(ui, window));
        }
        egui::Panel::top("heading")
            .show_separator_line(false)
            .frame(frame.inner_margin(egui::Margin::symmetric(MARGIN, 18)))
            .show(ui, |ui| {
                let heading = Heading { name: NAME, can_add: !is_empty, can_sort: true };
                self.view.heading(ui, window, &heading);
            });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if !is_empty {
                self.grid(ui);
                return;
            }
            let hint = "Drop several to merge them, or one to split it or rearrange its pages.";
            if invitation(ui, LOOK, "Drop PDFs here", hint, "Add PDFs") {
                self.view.pick_files(window);
            }
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let has_several = self.view.desk().only_file().is_none();
        let size = self.size;
        let pages_before = if self.into_parts { self.view.pages_before() } else { Vec::new() };
        let note = |place: usize, card: &DeskCard| {
            let origin = card.origin().filter(|_| has_several);
            let part = pages_before.get(place).filter(|_| card.wanted);
            let part = part.map(|before| format!("In PDF {}", before / size + 1));
            part.into_iter().chain(origin).collect::<Vec<_>>().join(", ")
        };
        self.view.grid(ui, &note);
    }

    /// The choices on top, and saving at the bottom.
    fn side(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        self.suggest_name();
        let plan = self.plan();
        egui::Panel::bottom("save")
            .frame(egui::Frame::new().inner_margin(egui::Margin { top: 16, ..Default::default() }))
            .show(ui, |ui| {
                if let Some(order) = self.view.save.show(ui, window, &plan) {
                    let work = self.work();
                    self.view.start(ui.ctx(), order, work);
                }
            });
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let enabled = !self.view.save.is_busy();
                self.page_options(ui, enabled);
                self.output_options(ui, enabled);
            });
        });
    }

    fn page_options(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let count = self.view.count_of_only_pdf();
        // With several PDFs, a number could mean a page of any of them.
        if let (Some(count), Some((left, picked))) = (count, self.view.desk().pages_of_only_pdf()) {
            if let Some(pages) = self.picker.field(ui, &Choice { picked, left, count }, enabled) {
                self.view.change(|desk| desk.want_pages(&pages));
            }
            ui.add_space(8.0);
        }
        let can_turn = enabled && !self.view.desk().has_only_stacks();
        if theme::button(ui, icon::TURN, "Turn all right", can_turn).clicked() {
            self.view.change(Desk::turn_all_right);
        }
        let can_start_over = enabled && !self.view.desk().is_fresh(count);
        if theme::button(ui, icon::UNDO, "Start over", can_start_over).clicked() {
            self.view.change(|desk| desk.start_over(count));
        }
        ui.add_space(16.0);
    }

    fn output_options(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let before = (self.into_parts, self.size);
        if theme::choice(ui, !self.into_parts, "One PDF", "Everything together", enabled).clicked() {
            self.into_parts = false;
        }
        let detail = "Each part becomes its own PDF";
        if theme::choice(ui, self.into_parts, "Equal parts", detail, enabled).clicked() {
            self.into_parts = true;
        }
        if self.into_parts {
            ui.add_space(12.0);
            let most = self.view.wanted().page_count().unwrap_or(self.size).max(1);
            SIZE_STEPPER.show(ui, &mut self.size, 1..=most, enabled);
        }
        if before != (self.into_parts, self.size) {
            self.view.save.work_changed();
            ui.ctx().request_repaint();
        }
    }

    fn suggest_name(&mut self) {
        let files = self.view.desk().files();
        let name = match &files[..] {
            [] => return,
            [file] => {
                let name = file.path.file_stem().unwrap_or_default().to_string_lossy();
                format!("{name}{}", if self.into_parts { " parts" } else { " edited" })
            }
            _ => "merged".to_string(),
        };
        self.view.save.propose_name(name);
    }

    fn plan(&mut self) -> Plan {
        let count = self.view.count_of_only_pdf();
        let wanted = self.view.wanted();
        let pages = wanted.page_count();
        let muted = |text: &str| (COLORS.muted, text.to_string());
        if self.into_parts {
            let parts = pages.map_or(0, |pages| pages.div_ceil(self.size));
            return Plan {
                ending: "",
                compressed: Some(Compressed::PDFS),
                action: if parts > 1 { format!("Export {parts} PDFs") } else { "Export".to_string() },
                busy: "Splitting…",
                ready: parts > 1,
                hint: wanted.hint().or((parts == 1).then(|| muted("That is everything in one part."))),
            };
        }
        let is_changed = !self.view.desk().is_one_untouched_pdf(count);
        Plan {
            ending: ".pdf",
            compressed: Some(Compressed::PDF),
            action: match pages {
                Some(pages) => format!("Export {}", page_count_text(pages)),
                None => "Export".to_string(),
            },
            busy: "Making the PDF…",
            ready: !wanted.is_empty() && is_changed,
            hint: wanted.hint().or((!is_changed).then(|| muted("Nothing has been changed yet."))),
        }
    }

    fn work(&mut self) -> Work {
        let (files, parts) = self.view.parts();
        let originals = self.view.desk().originals();
        let size = self.into_parts.then_some(self.size);
        Box::new(move |output, if_taken, progress| {
            // Also those that were left out.
            check_output_is_not_an_input(&originals, output)?;
            let Assembled { file_count, page_count, warnings } = match size {
                Some(size) => assemble_every(&files, &parts, size, output, progress)?,
                None => assemble(&files, &parts, output, if_taken, progress)?,
            };
            let pages = page_count_text(page_count);
            let summary = match (size, files.len()) {
                (Some(_), _) => format!("{file_count} PDFs, {pages}"),
                (None, 2..) => format!("From {} PDFs, {pages}", files.len()),
                _ => pages,
            };
            Ok(Done { summary, warnings, ..Done::default() })
        })
    }
}
