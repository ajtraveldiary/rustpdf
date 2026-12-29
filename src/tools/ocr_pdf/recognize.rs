//! Makes the text in scanned pages searchable. The scans themselves stay exactly as they are.

use std::path::{Path, PathBuf};

use image::RgbImage;
use lopdf::ObjectId;
use rayon::prelude::*;

use super::engine::PageText;
use super::existing_text::has_text;
use super::overlay::{View, add_text};
use crate::pdf::output::file_name;
use crate::pdf::render::{open_to_draw, page_picture, page_size};
use crate::pdf::source::{add_opening_warnings, add_signature_warning, load};
use crate::pdf::workers::on_all_cores;
use crate::pdf::{IfTaken, PdfError, Progress, check_output_is_not_an_input, save_pdf};

/// What the reading works best with.
const DOTS_PER_INCH: f32 = 300.0;
const POINTS_PER_INCH: f32 = 72.0;
/// Pages can state any size. More pixels than this take long to read and add nothing.
const LONGEST_SIDE: f32 = 6000.0;

#[derive(Debug)]
pub struct TextReport {
    /// Pages whose text was read.
    pub read: usize,
    /// Pages that had text already.
    pub skipped: usize,
    /// What was read, with an empty line between pages.
    pub text: String,
    pub warnings: Vec<String>,
}

/// Reads the picture of a page, with so many dots to an inch.
pub type Reader<'a> = &'a (dyn Fn(&RgbImage, u32) -> Result<PageText, PdfError> + Sync);

/// Saves a copy of `input` at `output` in which text can be found and copied.
pub fn make_searchable(
    input: &Path,
    reader: Reader,
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<TextReport, PdfError> {
    check_output_is_not_an_input(&[PathBuf::from(input)], output)?;
    let file = file_name(input);
    let mut doc = load(input)?;
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    if pages.is_empty() {
        return Err(PdfError::NoPages { file });
    }
    let mut warnings = Vec::new();
    add_opening_warnings(&doc, &pages, &file, &mut warnings);
    add_signature_warning(&doc, &file, &mut warnings);

    let scans: Vec<usize> = (0..pages.len()).filter(|page| !has_text(&doc, pages[*page])).collect();
    if scans.is_empty() {
        let message = format!("The text in {file} can already be searched, so nothing was saved.");
        return Err(PdfError::TextRecognition(message));
    }
    progress.begin(scans.len());
    let texts = read_pages(input, pages.len(), &scans, reader, progress)?;
    let mut plain = Vec::with_capacity(texts.len());
    for (page, view, text) in texts {
        plain.push(text.plain.trim().to_string());
        let added = pages.get(page).and_then(|id| add_text(&mut doc, *id, &view, text.layer));
        added.ok_or(PdfError::PageNotDrawn { page: page + 1 })?;
    }
    doc.prune_objects();
    doc.compress();
    save_pdf(&mut doc, output, if_taken)?;
    // Blank pages have nothing to add.
    plain.retain(|text| !text.is_empty());
    let text = plain.join("\n\n");
    Ok(TextReport { read: scans.len(), skipped: pages.len() - scans.len(), text, warnings })
}

fn read_pages(
    input: &Path,
    page_count: usize,
    pages: &[usize],
    reader: Reader,
    progress: &Progress,
) -> Result<Vec<(usize, View, PageText)>, PdfError> {
    let pdf = open_to_draw(input)?;
    if pdf.pages().len() != page_count {
        return Err(PdfError::PagesDiffer { file: file_name(input) });
    }
    let read = |page: &usize| {
        progress.check()?;
        let not_drawn = || PdfError::PageNotDrawn { page: page + 1 };
        let (width, height) = page_size(&pdf, *page).ok_or_else(not_drawn)?;
        let longest = width.max(height);
        let pixels = (longest / POINTS_PER_INCH * DOTS_PER_INCH).min(LONGEST_SIDE);
        let picture = page_picture(&pdf, *page, pixels).ok_or_else(not_drawn)?;
        let dots_per_inch = (pixels / longest * POINTS_PER_INCH).round().max(1.0) as u32;
        let text = reader(&picture, dots_per_inch)?;
        let view = pdf.pages().get(*page).map(View::of).ok_or_else(not_drawn)?;
        progress.step()?;
        Ok((*page, view, text))
    };
    on_all_cores(|| pages.par_iter().map(read).collect())
}
