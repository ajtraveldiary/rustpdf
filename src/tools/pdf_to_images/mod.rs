//! Saves pages of a PDF as pictures.

mod export;

use eframe::egui::{self, Color32};

pub use self::export::{Export, ExportReport, Format, export_pages};
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::page_count_text;
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::picker::PagePicker;
use crate::screen::save::{Compressed, Plan};
use crate::theme::{self, COLORS, icon, tool_color};
use crate::tools::compress_pdf::{Level, size_text, smaller_text};

pub type PdfToImagesTool = PageScreen<PdfToImages>;

const FOR_SCREENS: f32 = 150.0;
const FOR_PRINT: f32 = 300.0;

#[derive(Default)]
pub struct PdfToImages {
    picker: PagePicker,
    format: Format,
    is_for_print: bool,
}

impl PdfToImages {
    fn export(&self, pages: &Pages, compressed: Option<u8>) -> Work {
        let input = pages.path().to_path_buf();
        let export = Export {
            pages: pages.picked().iter().copied().collect(),
            format: self.format,
            dots_per_inch: if self.is_for_print { FOR_PRINT } else { FOR_SCREENS },
            compressed,
        };
        Box::new(move |output, if_taken, progress| {
            let ExportReport { sizes, mut warnings } =
                export_pages(&input, &export, output, if_taken, progress)?;
            let is_smaller = sizes.is_some_and(|(full, now)| now < full);
            if let Some((full, now)) = sizes.filter(|_| !is_smaller) {
                let (full, now) = (size_text(full), size_text(now));
                warnings.push(format!(
                    "This did not get smaller: it takes {now}, and a quick export takes {full}. Use that instead."
                ));
            }
            let note = sizes.filter(|_| is_smaller).map(|(full, now)| smaller_text(full, now));
            Ok(Done { summary: page_count_text(export.pages.len()), note, warnings })
        })
    }
}

impl PageTask for PdfToImages {
    const WORDS: Words = Words {
        name: "PDF to images",
        description: "Pages as PNG or JPG",
        hint: "Every page becomes a picture, or only the ones you pick.",
        suffix: " pages",
    };
    const ICON: &'static str = icon::CAMERA;
    const COLOR: Color32 = tool_color::ORANGE;
    const ALL_PICKED: bool = true;

    fn mode(&self) -> Mode {
        Mode::Pick
    }

    fn opened(&mut self) {
        self.picker = PagePicker::default();
    }

    fn options(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        let before = (self.format, self.is_for_print);
        let picked = self.picker.show(ui, pages, enabled);
        ui.add_space(8.0);
        for (format, title, detail) in
            [(Format::Png, "PNG", "Exact, best for text"), (Format::Jpg, "JPG", "Smaller, best for photos")]
        {
            if theme::choice(ui, self.format == format, title, detail, enabled).clicked() {
                self.format = format;
            }
        }
        ui.add_space(8.0);
        theme::checkbox(ui, &mut self.is_for_print, "Extra sharp, for printing", enabled);
        picked || before != (self.format, self.is_for_print)
    }

    fn plan(&self, pages: &Pages) -> Plan {
        let picked = pages.picked().len();
        let hint = (picked == 0).then(|| (COLORS.muted, "Pick at least one page.".to_string()));
        Plan {
            ending: if picked == 1 { self.format.ending() } else { "" },
            compressed: Some(Compressed {
                ending: if picked == 1 { Format::Jpg.ending() } else { "" },
                heading: "Compressed, as JPG",
            }),
            action: match picked {
                0 => "Export".to_string(),
                1 => "Export 1 image".to_string(),
                _ => format!("Export {picked} images"),
            },
            busy: "Drawing pages…",
            ready: picked > 0,
            hint: opening_problem(pages).or(hint),
        }
    }

    fn work(&self, pages: &Pages) -> Work {
        self.export(pages, None)
    }

    /// The images keep their width and height, but JPG leaves out more detail.
    fn compressed_work(&self, pages: &Pages, level: Level) -> Work {
        let jpeg_quality = match level {
            Level::Small => 50,
            Level::Balanced => 65,
            Level::Sharp => 80,
        };
        self.export(pages, Some(jpeg_quality))
    }
}
