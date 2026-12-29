//! Draws PDF pages, and opens pictures that will become pages.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::Pixmap;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};

use super::PdfError;
use super::output::file_name;

const PICTURE_ENDINGS: [&str; 3] = ["jpg", "jpeg", "png"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenProblem {
    Locked,
    Unreadable,
}

pub fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| PICTURE_ENDINGS.iter().any(|ending| extension.eq_ignore_ascii_case(ending)))
}

pub fn open_pdf(path: &Path) -> Result<Pdf, OpenProblem> {
    let data = fs::read(path).map_err(|_| OpenProblem::Unreadable)?;
    let pdf = Pdf::new(data).map_err(|error| match error {
        LoadPdfError::Decryption(_) => OpenProblem::Locked,
        LoadPdfError::Invalid => OpenProblem::Unreadable,
    })?;
    if pdf.pages().is_empty() { Err(OpenProblem::Unreadable) } else { Ok(pdf) }
}

/// Like [`open_pdf`], for work that has to say what went wrong.
pub fn open_to_draw(path: &Path) -> Result<Pdf, PdfError> {
    open_pdf(path).map_err(|problem| match problem {
        OpenProblem::Locked => PdfError::PasswordRequired { file: file_name(path) },
        OpenProblem::Unreadable => PdfError::NotDrawable { file: file_name(path) },
    })
}

/// Opens a picture the right way up: phones store how they were held, not a turned picture.
pub fn open_picture(path: &Path) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// Width and height of a page as it is seen, in points. There are 72 of those to an inch.
pub fn page_size(pdf: &Pdf, index: usize) -> Option<(f32, f32)> {
    let (width, height) = pdf.pages().get(index)?.render_dimensions();
    let usable = |side: f32| side.is_finite() && side > 0.0;
    (usable(width) && usable(height)).then_some((width, height))
}

/// Draws one page on white so that its longer side is `longest_side` pixels.
pub fn draw_page(pdf: &Pdf, index: usize, longest_side: f32) -> Option<Pixmap> {
    let (width, height) = page_size(pdf, index)?;
    let scale = longest_side / width.max(height);
    // The renderer rounds down, so a hair is added to get whole pixels. A page can also be so narrow that
    // there would be none.
    let whole = |side: f32| ((side * scale).round().max(1.0) + 0.01) / side;
    let settings = PixmapSettings { x_scale: whole(width), y_scale: whole(height), bg_color: WHITE };
    let page = pdf.pages().get(index)?;
    Some(render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &settings,
    ))
}

/// Like [`draw_page`], as a picture to save. A page that is too damaged to draw gives `None`.
pub fn page_picture(pdf: &Pdf, index: usize, longest_side: f32) -> Option<RgbImage> {
    let drawn = catch_unwind(AssertUnwindSafe(|| draw_page(pdf, index, longest_side))).ok()??;
    // The page lies on white, so there is no transparency to lose.
    let rgb = drawn.data_as_u8_slice().as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]);
    RgbImage::from_raw(drawn.width().into(), drawn.height().into(), rgb.collect())
}
