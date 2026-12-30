//! Makes one PDF from scanned pages and pages of other PDFs, in any order.

use std::fs;
use std::path::{Path, PathBuf};

use image::{GrayImage, ImageError};
use lopdf::{Dictionary, ObjectId, Stream, dictionary};

use crate::pdf::merger::Merger;
use crate::pdf::output::file_name;
use crate::pdf::source::{Source, add_loss_warnings};
use crate::pdf::{
    IfTaken, PageChoice, PdfError, Progress, Taker, Turn, check_output_is_not_an_input,
    may_hold_more_warning, save_pdf,
};
use crate::scanner::{ColorMode, ScannedPage};

const POINTS_PER_INCH: f32 = 72.0;
/// Anything lighter is white.
const MIDDLE_GRAY: u8 = 128;

/// What goes in the new PDF, one after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Scan {
        page: ScannedPage,
        turn: Turn,
    },
    /// One page of the PDF at this place among the files. No page may be used twice.
    Page {
        file: usize,
        choice: PageChoice,
    },
    /// All pages of the PDF at this place among the files.
    Whole {
        file: usize,
    },
}

#[derive(Debug)]
pub struct Assembled {
    pub page_count: usize,
    /// Things the user should know about that did not stop the work.
    pub warnings: Vec<String>,
}

/// Puts `parts` in a new PDF at `output`. Pages of `files` are copied, never redrawn.
pub fn assemble(
    files: &[PathBuf],
    parts: &[Part],
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<Assembled, PdfError> {
    if parts.is_empty() {
        return Err(PdfError::NoPagesChosen);
    }
    check_output_is_not_an_input(files, output)?;
    let scans = parts.iter().filter(|part| matches!(part, Part::Scan { .. })).count();
    progress.begin(files.len() + scans);

    let mut warnings = Vec::new();
    let mut merger = Merger::new();
    let mut taken = Vec::with_capacity(files.len());
    for (file, path) in files.iter().enumerate() {
        progress.check()?;
        taken.push(take(&mut merger, file, path, parts, &mut warnings)?.into_iter());
        progress.step()?;
    }
    let mut pages = Vec::new();
    for part in parts {
        match part {
            Part::Scan { page, turn } => {
                pages.push(add_scan(&mut merger, page, *turn)?);
                progress.step()?;
            }
            Part::Page { file, .. } => pages.extend(taken.get_mut(*file).and_then(Iterator::next)),
            Part::Whole { file } => pages.extend(taken.get_mut(*file).into_iter().flatten()),
        }
    }
    let page_count = pages.len();
    save_pdf(&mut merger.finish(pages), output, if_taken)?;
    Ok(Assembled { page_count, warnings })
}

/// Adds the pages of one PDF that are used, and nothing else of it. Returns them in the order of `parts`.
fn take(
    merger: &mut Merger,
    file: usize,
    path: &Path,
    parts: &[Part],
    warnings: &mut Vec<String>,
) -> Result<Vec<ObjectId>, PdfError> {
    let source = Source::open(path, warnings)?;
    let page_count = source.doc.page_iter().count();
    let mut choices: Vec<PageChoice> = Vec::new();
    for part in parts {
        match part {
            Part::Page { file: from, choice } if *from == file => choices.push(*choice),
            Part::Whole { file: from } if *from == file => {
                choices.extend((0..page_count).map(|page| PageChoice { page, turn: Turn::default() }));
            }
            _ => {}
        }
    }
    if choices.is_empty() {
        return Ok(Vec::new());
    }
    if choices.iter().any(|choice| choice.page >= page_count) {
        return Err(PdfError::PagesDiffer { file: source.file });
    }
    add_loss_warnings(&source.doc, &source.file, warnings);
    let taken = Taker::new(&source.doc).take(&choices);
    if taken.may_hold_more {
        warnings.push(may_hold_more_warning(&source.file));
    }
    Ok(merger.add(Source { doc: taken.doc, ..source }, warnings))
}

/// Adds a page as large as the paper that was scanned.
fn add_scan(merger: &mut Merger, page: &ScannedPage, turn: Turn) -> Result<ObjectId, PdfError> {
    let image = merger.add_object(scan_image(page)?);
    let points = |dots: u32| dots as f32 * POINTS_PER_INCH / page.dots_per_inch as f32;
    let (width, height) = (points(page.width), points(page.height));
    let content = format!("q {width:.3} 0 0 {height:.3} 0 0 cm /Picture Do Q");
    let content = merger.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
    let mut dict = dictionary! {
        "Type" => "Page",
        "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Picture" => image } },
        "Contents" => content,
    };
    if turn != Turn::default() {
        dict.set("Rotate", i64::from(turn.degrees()));
    }
    Ok(merger.add_page(dict))
}

fn scan_image(page: &ScannedPage) -> Result<Stream, PdfError> {
    let unreadable = |source| PdfError::UnreadablePicture { file: file_name(&page.path), source };
    let is_black_and_white = page.color == ColorMode::BlackAndWhite;
    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image",
        "Width" => i64::from(page.width), "Height" => i64::from(page.height),
        "ColorSpace" => if page.color == ColorMode::Color { "DeviceRGB" } else { "DeviceGray" },
        "BitsPerComponent" => if is_black_and_white { 1 } else { 8 },
    };
    if is_black_and_white {
        let picture = image::open(&page.path).map_err(unreadable)?.into_luma8();
        let mut image = Stream::new(dict, one_bit_each(&picture));
        // Without compression it is only larger.
        let _ = image.compress();
        return Ok(image);
    }
    let data = fs::read(&page.path).map_err(|error| unreadable(ImageError::IoError(error)))?;
    dict.set("Filter", "DCTDecode");
    Ok(Stream::new(dict, data).with_compression(false))
}

/// Eight pixels in each byte, white as one. Every row starts with a new byte.
fn one_bit_each(picture: &GrayImage) -> Vec<u8> {
    let row_length = picture.width().max(1) as usize;
    let byte = |pixels: &[u8]| {
        let bits = pixels.iter().enumerate();
        bits.fold(0, |byte, (place, light)| byte | (u8::from(*light >= MIDDLE_GRAY) << (7 - place)))
    };
    picture.as_raw().chunks(row_length).flat_map(|row| row.chunks(8).map(byte)).collect()
}

#[cfg(test)]
mod tests {
    use image::Luma;

    use super::*;

    #[test]
    fn rows_of_pixels_start_with_a_new_byte() {
        let picture =
            GrayImage::from_fn(10, 2, |x, y| Luma([if x == 0 || (x == 9 && y == 1) { 255 } else { 0 }]));

        assert_eq!(one_bit_each(&picture), [0b1000_0000, 0, 0b1000_0000, 0b0100_0000]);
    }
}
