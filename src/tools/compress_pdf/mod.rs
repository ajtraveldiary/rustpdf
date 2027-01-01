//! Saves a smaller copy of a PDF.

mod compress;
mod shrink;
mod uses;

use eframe::egui::{self, Color32};

pub use self::compress::{CompressReport, Level, compress};
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::save::Plan;
use crate::theme::{self, icon, tool_color};

/// What the levels are called, and what they mean.
pub const LEVELS: [(Level, &str, &str); 3] = [
    (Level::Small, "Smallest", "Images lose some detail"),
    (Level::Balanced, "Balanced", "Good on screens and on paper"),
    (Level::Sharp, "Sharpest", "For printing"),
];

pub type CompressPdfTool = PageScreen<Compress>;

#[derive(Default)]
pub struct Compress {
    level: Level,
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

    fn options(&mut self, ui: &mut egui::Ui, _pages: &mut Pages, enabled: bool) -> bool {
        let before = self.level;
        for (level, title, detail) in LEVELS {
            if theme::choice(ui, self.level == level, title, detail, enabled).clicked() {
                self.level = level;
            }
        }
        before != self.level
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
        let level = self.level;
        Box::new(move |output, if_taken, progress| {
            let report = compress(&input, level, output, if_taken, progress)?;
            Ok(Done {
                summary: format!("{}, was {}", size_text(report.after), size_text(report.before)),
                note: Some(smaller_text(report.before, report.after)),
                warnings: report.warnings,
            })
        })
    }
}

/// How much smaller a file became, from its sizes in bytes.
pub fn smaller_text(before: u64, after: u64) -> String {
    let saved = 100 - after * 100 / before.max(1);
    format!("{} instead of {}, {saved}% smaller.", size_text(after), size_text(before))
}

pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let kilobytes = bytes as f64 / KB;
    match kilobytes {
        ..KB => format!("{:.0} KB", kilobytes.ceil()),
        ..10_240.0 => format!("{:.1} MB", kilobytes / KB),
        _ => format!("{:.0} MB", kilobytes / KB),
    }
}

#[cfg(test)]
mod tests {
    use super::size_text;

    #[test]
    fn file_sizes_are_easy_to_read() {
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(200 * 1024), "200 KB");
        assert_eq!(size_text(1_572_864), "1.5 MB");
        assert_eq!(size_text(52_428_800), "50 MB");
    }
}
