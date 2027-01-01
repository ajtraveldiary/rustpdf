//! Takes pages out of a PDF, or cuts it into parts of equal length.

mod split;

use eframe::egui::{self, Color32};

pub use self::split::{SplitReport, split_every};
use crate::pdf::{PageChoice, Turn, save_pages};
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::page_count_text;
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::picker::PagePicker;
use crate::screen::save::{Compressed, Plan};
use crate::theme::{self, COLORS, icon, tool_color};

pub type SplitPdfTool = PageScreen<Split>;

pub struct Split {
    into_parts: bool,
    /// Pages in each part.
    size: usize,
    picker: PagePicker,
}

impl Default for Split {
    fn default() -> Self {
        Self { into_parts: false, size: 1, picker: PagePicker::default() }
    }
}

impl PageTask for Split {
    const WORDS: Words = Words {
        name: "Split PDF",
        description: "Take pages out",
        hint: "Pick the pages to keep, or cut it into equal parts.",
        suffix: " pages",
    };
    const ICON: &'static str = icon::CUT;
    const COLOR: Color32 = tool_color::RED;

    fn mode(&self) -> Mode {
        if self.into_parts { Mode::Look } else { Mode::Pick }
    }

    fn note(&self, place: usize) -> String {
        if self.into_parts { format!("In PDF {}", place / self.size + 1) } else { String::new() }
    }

    fn opened(&mut self) {
        self.size = 1;
        self.picker = PagePicker::default();
    }

    fn options(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        let before = (self.into_parts, self.size);
        let pick = theme::choice(ui, !self.into_parts, "Pages I pick", "Together in one new PDF", enabled);
        if pick.clicked() {
            self.into_parts = false;
        }
        let parts =
            theme::choice(ui, self.into_parts, "Equal parts", "Each part becomes its own PDF", enabled);
        if parts.clicked() {
            self.into_parts = true;
        }
        ui.add_space(12.0);
        let mut changed = false;
        if self.into_parts {
            size_stepper(ui, &mut self.size, pages.count().max(1), enabled);
        } else {
            changed = self.picker.show(ui, pages, enabled);
            ui.colored_label(COLORS.muted, "Or click pages. Shift+click picks a whole range.");
        }
        changed || before != (self.into_parts, self.size)
    }

    fn plan(&self, pages: &Pages) -> Plan {
        let problem = opening_problem(pages);
        if self.into_parts {
            let parts = pages.count().div_ceil(self.size);
            let hint = (parts == 1).then(|| (COLORS.muted, "That is the whole PDF in one part.".to_string()));
            return Plan {
                ending: "",
                compressed: Some(Compressed::PDFS),
                action: if parts > 1 { format!("Export {parts} PDFs") } else { "Export".to_string() },
                busy: "Splitting…",
                ready: parts > 1,
                hint: problem.or(hint),
            };
        }
        let picked = pages.picked().len();
        let hint = (picked == 0).then(|| (COLORS.muted, "Pick at least one page.".to_string()));
        Plan {
            ending: ".pdf",
            compressed: Some(Compressed::PDF),
            action: if picked > 0 {
                format!("Export {}", page_count_text(picked))
            } else {
                "Export".to_string()
            },
            busy: "Exporting…",
            ready: picked > 0,
            hint: problem.or(hint),
        }
    }

    fn work(&self, pages: &Pages) -> Work {
        let input = pages.path().to_path_buf();
        if self.into_parts {
            let size = self.size;
            return Box::new(move |output, _, progress| {
                let report = split_every(&input, size, output, progress)?;
                let summary = format!("{} PDFs, {}", report.file_count, page_count_text(report.page_count));
                Ok(Done { summary, warnings: report.warnings, ..Done::default() })
            });
        }
        let picked: Vec<PageChoice> =
            pages.picked().iter().map(|page| PageChoice { page: *page, turn: Turn::default() }).collect();
        let total = pages.count();
        Box::new(move |output, if_taken, _| {
            let warnings = save_pages(&input, &picked, output, if_taken)?;
            Ok(Done { summary: format!("{} of {total} pages", picked.len()), warnings, ..Done::default() })
        })
    }
}

fn size_stepper(ui: &mut egui::Ui, size: &mut usize, most: usize, enabled: bool) {
    let label = ui.colored_label(COLORS.muted, "Pages in each PDF");
    ui.horizontal(|ui| {
        if theme::icon_button(ui, icon::FEWER, "Fewer pages", enabled && *size > 1).clicked() {
            *size -= 1;
        }
        let number = egui::DragValue::new(size).range(1..=most).speed(0.05);
        ui.add_enabled(enabled, number).labelled_by(label.id);
        if theme::icon_button(ui, icon::ADD, "More pages", enabled && *size < most).clicked() {
            *size += 1;
        }
    });
}
