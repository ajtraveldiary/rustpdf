//! Makes a PDF out of pictures, one on each page.

mod build;
mod embed;

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};

pub use self::build::{PageSize, join_pictures};
use crate::pdf::render::is_picture;
use crate::screen::job::{Done, Work};
use crate::screen::join::{JoinScreen, JoinTask, Words};
use crate::screen::page_count_text;
use crate::theme::{self, icon, tool_color};

pub type ImagesToPdfTool = JoinScreen<ImagesToPdf>;

#[derive(Default)]
pub struct ImagesToPdf {
    size: PageSize,
}

impl JoinTask for ImagesToPdf {
    const WORDS: Words = Words {
        name: "Images to PDF",
        description: "Photos and scans",
        add: "Add images",
        invitation: "Drop images here",
        hint: "JPG and PNG. Drag them into order, one goes on each page.",
        only: "only JPG and PNG images can be used",
        one: "image",
        many: "images",
        busy: "Making the PDF…",
        file_name: "images",
        endings: &["jpg", "jpeg", "png"],
    };
    const ICON: &'static str = icon::PICTURES;
    const COLOR: Color32 = tool_color::GREEN;
    const MIN_FILES: usize = 1;

    fn accepts(path: &Path) -> bool {
        is_picture(path)
    }

    fn action(&self, files: usize, _pages: Option<usize>) -> String {
        if files > 0 { format!("Make PDF, {}", page_count_text(files)) } else { "Make PDF".to_string() }
    }

    fn options(&mut self, ui: &mut egui::Ui, enabled: bool) -> bool {
        let choices = [
            (PageSize::A4, "A4 pages", "Each image fitted to the page"),
            (PageSize::Picture, "Same as the image", "No white borders"),
        ];
        let before = self.size;
        for (size, title, detail) in choices {
            if theme::choice(ui, self.size == size, title, detail, enabled).clicked() {
                self.size = size;
            }
        }
        ui.add_space(8.0);
        before != self.size
    }

    fn work(&self, files: Vec<PathBuf>) -> Work {
        let size = self.size;
        Box::new(move |output, if_taken, progress| {
            join_pictures(&files, size, output, if_taken, progress)?;
            Ok(Done { summary: page_count_text(files.len()), ..Done::default() })
        })
    }
}
