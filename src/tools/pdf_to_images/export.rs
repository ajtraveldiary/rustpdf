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
}

/// Saves the picture of a single page at `output`, or those of several in a new folder there. Returns
/// what the user should know about.
pub fn export_pages(
    input: &Path,
    export: &Export,
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<Vec<String>, PdfError> {
    let pdf = open_to_draw(input)?;
    progress.begin(export.pages.len());
    let pages = match export.pages.as_slice() {
        [] => return Err(PdfError::NoPagesChosen),
        [page] => {
            let (data, is_reduced) = draw(&pdf, *page, export)?;
            progress.step()?;
            save_file(output, if_taken, |writer| writer.write_all(&data))?;
            vec![(*page, is_reduced)]
        }
        pages => save_folder(output, |folder| {
            // With the same number of digits, every program lists them in order.
            let large = LargeWork::default();
            let digits = pdf.pages().len().to_string().len();
            let save = |page: &usize| {
                progress.check()?;
                let _turn = large.wait_turn(drawn_bytes(&pdf, *page, export));
                let (data, is_reduced) = draw(&pdf, *page, export)?;
                let path = folder.join(format!("page {:0digits$}{}", page + 1, export.format.ending()));
                fs::write(&path, data).map_err(|error| PdfError::saving(&path, error))?;
                progress.step()?;
                Ok((*page, is_reduced))
            };
            on_all_cores(|| pages.par_iter().map(save).collect())
        })?,
    };
    let reduced = pages.iter().filter(|(_, is_reduced)| *is_reduced);
    Ok(reduced
        .map(|(page, _)| format!("Page {} is very large, so it was made less sharp.", page + 1))
        .collect())
}

/// How much memory drawing a page takes, with four bytes for each pixel.
fn drawn_bytes(pdf: &Pdf, page: usize, export: &Export) -> usize {
    let scale = export.dots_per_inch / POINTS_PER_INCH;
    let pixels = page_size(pdf, page).map_or(0.0, |(width, height)| width * scale * height * scale);
    pixels.min(MOST_PIXELS) as usize * 4
}

/// The picture file, and whether it has fewer pixels than asked for.
fn draw(pdf: &Pdf, page: usize, export: &Export) -> Result<(Vec<u8>, bool), PdfError> {
    let not_drawn = || PdfError::PageNotDrawn { page: page + 1 };
    let (width, height) = page_size(pdf, page).ok_or_else(not_drawn)?;
    let scale = export.dots_per_inch / POINTS_PER_INCH;
    let most = (MOST_PIXELS / (width * height)).sqrt().min(MOST_ON_A_SIDE / width.max(height));
    let picture = page_picture(pdf, page, width.max(height) * scale.min(most)).ok_or_else(not_drawn)?;
    let data = encode(&picture, export.format).ok_or_else(not_drawn)?;
    Ok((data, most < scale))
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
