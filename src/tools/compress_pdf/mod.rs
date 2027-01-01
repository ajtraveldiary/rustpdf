//! Saves a smaller copy of a PDF.

mod compress;
mod limit;
mod pages;
mod shrink;
mod uses;

use std::fs;

use eframe::egui::{self, Color32};

pub use self::compress::{CompressReport, Goal, Level, compress};
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::save::Plan;
use crate::theme::{self, COLORS, Stepper, icon, tool_color};

/// What the levels are called, and what they mean.
pub const LEVELS: [(Level, &str, &str); 3] = [
    (Level::Small, "Smallest", "Images lose some detail"),
    (Level::Balanced, "Balanced", "Good on screens and on paper"),
    (Level::Sharp, "Sharpest", "For printing"),
];

pub type CompressPdfTool = PageScreen<Compress>;

const KB: u64 = 1024;
const LIMIT_STEPPER: Stepper =
    Stepper { label: "KB for each page", less: "Smaller", more: "Larger", step: 10, speed: 1.0 };
const MOST_KILOBYTES: usize = 10_000;

pub struct Compress {
    level: Level,
    has_limit: bool,
    /// The most for each page, used when there is a limit.
    kilobytes: usize,
    /// Size of the open PDF in bytes, once it has been looked up. Zero if that failed.
    size: Option<u64>,
}

impl Default for Compress {
    fn default() -> Self {
        Self { level: Level::default(), has_limit: false, kilobytes: 100, size: None }
    }
}

impl Compress {
    fn limit(&self) -> u64 {
        self.kilobytes as u64 * KB
    }

    fn goal(&self) -> Goal {
        if self.has_limit { Goal::PerPage(self.limit()) } else { self.level.into() }
    }

    fn limit_options(&mut self, ui: &mut egui::Ui, pages: &Pages, enabled: bool) {
        ui.add_space(12.0);
        LIMIT_STEPPER.show(ui, &mut self.kilobytes, 1..=MOST_KILOBYTES, enabled);
        let size = self.size.unwrap_or(0);
        if size > 0 && pages.count() > 0 {
            let average = size_text(size.div_ceil(pages.count() as u64));
            ui.colored_label(COLORS.muted, format!("Now {average} per page on average."));
        }
        let detail = "No page may take more than this, so pages with large images lose the most detail.";
        ui.colored_label(COLORS.muted, detail);
    }
}

impl PageTask for Compress {
    const WORDS: Words = Words {
        name: "Compress PDF",
        description: "Make it smaller",
        hint: "Mostly makes images smaller. Text stays sharp.",
        suffix: " compressed",
    };
    const ICON: &'static str = icon::SHRINK;
    const COLOR: Color32 = tool_color::TEAL;

    fn mode(&self) -> Mode {
        Mode::Look
    }

    fn opened(&mut self) {
        self.size = None;
    }

    fn options(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        self.size.get_or_insert_with(|| fs::metadata(pages.path()).map_or(0, |file| file.len()));
        let before = self.goal();
        for (level, title, detail) in LEVELS {
            let selected = !self.has_limit && self.level == level;
            if theme::choice(ui, selected, title, detail, enabled).clicked() {
                self.level = level;
                self.has_limit = false;
            }
        }
        let detail = "Images as sharp as your limit allows";
        if theme::choice(ui, self.has_limit, "Size per page", detail, enabled).clicked() {
            self.has_limit = true;
        }
        if self.has_limit {
            self.limit_options(ui, pages, enabled);
        }
        before != self.goal()
    }

    fn plan(&self, pages: &Pages) -> Plan {
        Plan {
            ending: ".pdf",
            // The choices above are the same ones.
            compressed: None,
            action: "Export".to_string(),
            busy: "Compressing…",
            ready: pages.count() > 0,
            hint: opening_problem(pages),
        }
    }

    fn work(&self, pages: &Pages) -> Work {
        let input = pages.path().to_path_buf();
        let goal = self.goal();
        Box::new(move |output, if_taken, progress| {
            let report = compress(&input, goal, output, if_taken, progress)?;
            let largest =
                report.largest_page.map(|size| format!(" The largest page takes {}.", size_text(size)));
            let largest = largest.unwrap_or_default();
            Ok(Done {
                summary: format!("{}, was {}", size_text(report.after), size_text(report.before)),
                note: Some(format!("{}{largest}", smaller_text(report.before, report.after))),
                warnings: report.warnings,
            })
        })
    }
}

/// How much smaller a file became, from its sizes in bytes.
pub fn smaller_text(before: u64, after: u64) -> String {
    let (was, is) = (size_text(before), size_text(after));
    // Pages can get within a limit without the file getting smaller.
    if after >= before {
        return format!("{is} instead of {was}.");
    }
    format!("{is} instead of {was}, {}% smaller.", 100 - after * 100 / before)
}

pub fn size_text(bytes: u64) -> String {
    const STEP: f64 = KB as f64;
    let kilobytes = bytes as f64 / STEP;
    match kilobytes {
        ..STEP => format!("{:.0} KB", kilobytes.ceil()),
        ..10_240.0 => format!("{:.1} MB", kilobytes / STEP),
        _ => format!("{:.0} MB", kilobytes / STEP),
    }
}

#[cfg(test)]
mod tests {
    use super::{size_text, smaller_text};

    #[test]
    fn file_sizes_are_easy_to_read() {
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(200 * 1024), "200 KB");
        assert_eq!(size_text(1_572_864), "1.5 MB");
        assert_eq!(size_text(52_428_800), "50 MB");
    }

    #[test]
    fn a_file_that_grew_is_not_called_smaller() {
        assert_eq!(smaller_text(400 * 1024, 100 * 1024), "100 KB instead of 400 KB, 75% smaller.");
        assert_eq!(smaller_text(100 * 1024, 103 * 1024), "103 KB instead of 100 KB.");
    }
}
