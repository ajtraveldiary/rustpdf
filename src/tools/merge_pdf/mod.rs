//! Joins PDFs into one without flattening them: page contents are copied as they are.

mod forms;
mod layers;
mod merge;
mod outlines;

use std::path::{Path, PathBuf};

use eframe::egui::Color32;

pub use self::merge::{MergeReport, merge_files};
use crate::pdf::render::is_pdf;
use crate::screen::job::{Done, Work};
use crate::screen::join::{JoinScreen, JoinTask, Words};
use crate::screen::page_count_text;
use crate::theme::{icon, tool_color};

pub type MergePdfTool = JoinScreen<Merge>;

const MIN_FILES: usize = 2;

#[derive(Default)]
pub struct Merge;

impl JoinTask for Merge {
    const WORDS: Words = Words {
        name: "Merge PDF",
        description: "Join PDFs into one",
        add: "Add PDFs",
        invitation: "Drop PDFs here",
        hint: "Drag them into order, then merge. Text stays selectable.",
        only: "only PDFs can be merged",
        one: "PDF",
        many: "PDFs",
        busy: "Merging…",
        file_name: "merged",
        endings: &["pdf"],
    };
    const ICON: &'static str = icon::DOCUMENTS;
    const COLOR: Color32 = tool_color::BLUE;
    const MIN_FILES: usize = MIN_FILES;

    fn accepts(path: &Path) -> bool {
        is_pdf(path)
    }

    fn action(&self, files: usize, pages: Option<usize>) -> String {
        match pages {
            Some(pages) if files >= MIN_FILES => format!("Merge {}", page_count_text(pages)),
            _ => "Merge PDFs".to_string(),
        }
    }

    fn work(&self, files: Vec<PathBuf>) -> Work {
        Box::new(move |output, if_taken, _| {
            let report = merge_files(&files, output, if_taken)?;
            let summary = format!("{} PDFs, {}", files.len(), page_count_text(report.page_count));
            Ok(Done { summary, warnings: report.warnings, ..Done::default() })
        })
    }
}
