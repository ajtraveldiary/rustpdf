//! Makes scanned pages searchable.

mod engine;
mod existing_text;
mod overlay;
mod recognize;
mod setup;
mod spelling;

use eframe::egui::{self, Color32};

pub use self::engine::{Engine, Language, PageText};
pub use self::recognize::{Reader, TextReport, make_searchable};
use self::setup::Setup;
use crate::pdf::{PdfError, Progress};
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::page_count_text;
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::save::Plan;
use crate::theme::{self, icon, tool_color};

pub type OcrPdfTool = PageScreen<Ocr>;

#[derive(Default)]
pub struct Ocr {
    english_only: bool,
    setup: Setup,
}

impl Ocr {
    fn languages(&self) -> &'static [Language] {
        if self.english_only { &[Language::English] } else { &[Language::English, Language::Malayalam] }
    }
}

impl PageTask for Ocr {
    const WORDS: Words = Words {
        name: "Searchable scans",
        description: "Find and copy text",
        hint: "Reads the text in scans, so you can search and copy it.",
        suffix: " searchable",
    };
    const ICON: &'static str = icon::SCAN;
    const COLOR: Color32 = tool_color::PINK;

    fn mode(&self) -> Mode {
        Mode::Look
    }

    fn notice(&mut self, ui: &mut egui::Ui) {
        self.setup.look(ui.ctx());
        if let Some(missing) = self.setup.missing(self.languages()) {
            self.setup.show(ui, missing);
        }
    }

    fn options(&mut self, ui: &mut egui::Ui, _pages: &mut Pages, enabled: bool) -> bool {
        let before = self.english_only;
        for (english_only, title, detail) in
            [(false, "English and Malayalam", "Also when a page has both"), (true, "English only", "Faster")]
        {
            if theme::choice(ui, self.english_only == english_only, title, detail, enabled).clicked() {
                self.english_only = english_only;
            }
        }
        before != self.english_only
    }

    fn plan(&self, pages: &Pages) -> Plan {
        let is_ready = self.setup.engine().is_some() && self.setup.missing(self.languages()).is_none();
        Plan {
            ending: ".pdf",
            action: "Make searchable".to_string(),
            busy: "Reading pages…",
            ready: pages.count() > 0 && is_ready,
            hint: opening_problem(pages),
        }
    }

    fn work(&self, pages: &Pages) -> Work {
        let input = pages.path().to_path_buf();
        let engine = self.setup.engine().cloned();
        let languages = self.languages();
        Box::new(move |output, if_taken, progress: &Progress| {
            let missing = || PdfError::TextRecognition("Tesseract is not installed.".to_string());
            let engine = engine.ok_or_else(missing)?;
            let reader =
                |picture: &_, dots_per_inch| engine.read(picture, dots_per_inch, languages, progress);
            let report = make_searchable(&input, &reader, output, if_taken, progress)?;
            let skipped = match report.skipped {
                0 => String::new(),
                1 => " 1 page already had text, so Copy text leaves it out.".to_string(),
                skipped => format!(" {skipped} pages already had text, so Copy text leaves them out."),
            };
            Ok(Done {
                summary: format!("{} read", page_count_text(report.read)),
                note: Some(format!("Read the text on {}.{skipped}", page_count_text(report.read))),
                text: Some(report.text),
                warnings: report.warnings,
            })
        })
    }
}
