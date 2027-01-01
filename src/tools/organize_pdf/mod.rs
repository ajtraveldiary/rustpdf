//! Moves, turns and removes the pages of a PDF, and saves the result as a new one.

use eframe::egui::{self, Color32};

use crate::pdf::save_pages;
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::page_count_text;
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::save::{Compressed, Plan};
use crate::theme::{self, COLORS, icon, tool_color};

pub type OrganizePdfTool = PageScreen<Organize>;

#[derive(Default)]
pub struct Organize;

impl PageTask for Organize {
    const WORDS: Words = Words {
        name: "Organize pages",
        description: "Move, turn, remove",
        hint: "Drag pages into order, turn them or take some out.",
        suffix: " organized",
    };
    const ICON: &'static str = icon::PAGES;
    const COLOR: Color32 = tool_color::PURPLE;

    fn mode(&self) -> Mode {
        Mode::Arrange
    }

    fn options(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        let has_pages = !pages.choices().is_empty();
        let mut changed = false;
        if theme::button(ui, icon::TURN, "Turn all right", enabled && has_pages).clicked() {
            pages.turn_all_right();
            changed = true;
        }
        if theme::button(ui, icon::UNDO, "Start over", enabled && !pages.is_unchanged()).clicked() {
            pages.start_over();
            changed = true;
        }
        ui.add_space(8.0);
        ui.colored_label(COLORS.muted, "Drag a page to move it. Right-click it for more.");
        changed
    }

    fn plan(&self, pages: &Pages) -> Plan {
        let count = pages.choices().len();
        let is_changed = !pages.is_unchanged();
        let hint = match count {
            0 => Some("Keep at least one page."),
            _ if !is_changed => Some("Nothing has been changed yet."),
            _ => None,
        };
        Plan {
            ending: ".pdf",
            compressed: Some(Compressed::PDF),
            action: if count > 0 {
                format!("Export {}", page_count_text(count))
            } else {
                "Export".to_string()
            },
            busy: "Exporting…",
            ready: count > 0 && is_changed,
            hint: opening_problem(pages).or(hint.map(|hint| (COLORS.muted, hint.to_string()))),
        }
    }

    fn work(&self, pages: &Pages) -> Work {
        let input = pages.path().to_path_buf();
        let choices = pages.choices();
        Box::new(move |output, if_taken, _| {
            let warnings = save_pages(&input, &choices, output, if_taken)?;
            Ok(Done { summary: page_count_text(choices.len()), warnings, ..Done::default() })
        })
    }
}
