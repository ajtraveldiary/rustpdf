//! Draws pages and saves them as pictures.

use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;

use hayro::hayro_syntax::Pdf;
use image::{ImageFormat, RgbImage};
use rayon::prelude::*;

use crate::pdf::pictures::rgb_jpeg;
use crate::pdf::render::{open_to_draw, page_picture, page_size};
use crate::pdf::workers::{LargeWork, on_all_cores};
use crate::pdf::{IfTaken, PdfError, Progress, save_file, save_folder};

const POINTS_PER_INCH: f32 = 72.0;
/// Of 100.
const JPEG_QUALITY: u8 = 90;
/// Keeps a poster from using up the memory. An A4 page at 300 dots per inch has 9 million.
const MOST_PIXELS: f32 = 50_000_000.0;
/// Pictures can't be larger than this on any side.
const MOST_ON_A_SIDE: f32 = 30_000.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Png,
    Jpg,
}

impl Format {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Png => ".png",
            Self::Jpg => ".jpg",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Export {
    /// Counting from zero.
    pub pages: Vec<usize>,
    pub format: Format,
    pub dots_per_inch: f32,
    /// Makes smaller JPGs of this quality, of 100, instead of `format` in full quality.
    pub compressed: Option<u8>,
}

impl Export {
    fn ending(&self) -> &'static str {
        self.compressed.map_or(self.format, |_| Format::Jpg).ending()
    }
}

#[derive(Debug, Default)]
pub struct ExportReport {
    /// Size of all images in full quality and as they are now, in bytes, if they were compressed.
    pub sizes: Option<(u64, u64)>,
    pub warnings: Vec<String>,
}

struct Drawn {
    data: Vec<u8>,
    /// Size in full quality, if it was compressed.
    full_size: Option<u64>,
    /// Whether it has fewer pixels than asked for.
    is_reduced: bool,
}

/// What is left to know about a page once its image is on disk.
struct Exported {
    page: usize,
    size: u64,
    full_size: Option<u64>,
    is_reduced: bool,
}

impl Exported {
    fn new(page: usize, drawn: &Drawn) -> Self {
        let Drawn { data, full_size, is_reduced } = drawn;
        Self { page, size: data.len() as u64, full_size: *full_size, is_reduced: *is_reduced }
    }
}

/// Saves the picture of a single page at `output`, or those of several in a new folder there.
pub fn export_pages(
    input: &Path,
    export: &Export,
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<ExportReport, PdfError> {
    let pdf = open_to_draw(input)?;
    progress.begin(export.pages.len());
    let pages = match export.pages.as_slice() {
        [] => return Err(PdfError::NoPagesChosen),
        [page] => {
            let drawn = draw(&pdf, *page, export)?;
            progress.step()?;
            save_file(output, if_taken, |writer| writer.write_all(&drawn.data))?;
            vec![Exported::new(*page, &drawn)]
        }
        pages => save_folder(output, |folder| {
            // With the same number of digits, every program lists them in order.
            let large = LargeWork::default();
            let digits = pdf.pages().len().to_string().len();
            let save = |page: &usize| {
                progress.check()?;
                let _turn = large.wait_turn(drawn_bytes(&pdf, *page, export));
                let drawn = draw(&pdf, *page, export)?;
                let path = folder.join(format!("page {:0digits$}{}", page + 1, export.ending()));
                fs::write(&path, &drawn.data).map_err(|error| PdfError::saving(&path, error))?;
                progress.step()?;
                Ok(Exported::new(*page, &drawn))
            };
            on_all_cores(|| pages.par_iter().map(save).collect())
        })?,
    };
    let reduced = pages.iter().filter(|exported| exported.is_reduced);
    let warnings = reduced
        .map(|exported| format!("Page {} is very large, so it was made less sharp.", exported.page + 1))
        .collect();
    let full_size: Option<u64> = pages.iter().map(|exported| exported.full_size).sum();
    let size = pages.iter().map(|exported| exported.size).sum();
    Ok(ExportReport { sizes: full_size.map(|full_size| (full_size, size)), warnings })
}

/// How much memory drawing a page takes, with four bytes for each pixel.
fn drawn_bytes(pdf: &Pdf, page: usize, export: &Export) -> usize {
    let scale = export.dots_per_inch / POINTS_PER_INCH;
    let pixels = page_size(pdf, page).map_or(0.0, |(width, height)| width * scale * height * scale);
    pixels.min(MOST_PIXELS) as usize * 4
}

fn draw(pdf: &Pdf, page: usize, export: &Export) -> Result<Drawn, PdfError> {
    let not_drawn = || PdfError::PageNotDrawn { page: page + 1 };
    let (width, height) = page_size(pdf, page).ok_or_else(not_drawn)?;
    let scale = export.dots_per_inch / POINTS_PER_INCH;
    let most = (MOST_PIXELS / (width * height)).sqrt().min(MOST_ON_A_SIDE / width.max(height));
    let picture = page_picture(pdf, page, width.max(height) * scale.min(most)).ok_or_else(not_drawn)?;
    let is_reduced = most < scale;
    let full = encode(&picture, export.format).ok_or_else(not_drawn)?;
    let Some(quality) = export.compressed else {
        return Ok(Drawn { data: full, full_size: None, is_reduced });
    };
    let data = rgb_jpeg(&picture, quality).ok_or_else(not_drawn)?;
    Ok(Drawn { data, full_size: Some(full.len() as u64), is_reduced })
}

fn encode(picture: &RgbImage, format: Format) -> Option<Vec<u8>> {
    match format {
        Format::Jpg => rgb_jpeg(picture, JPEG_QUALITY),
        Format::Png => {
            let mut data = Cursor::new(Vec::new());
            picture.write_to(&mut data, ImageFormat::Png).ok()?;
            Some(data.into_inner())
        }
    }
}
