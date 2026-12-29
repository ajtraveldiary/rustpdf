//! Draws PDF pages as pictures for the screen. Merging never uses these.

use std::fs;
use std::path::Path;

use eframe::egui::ColorImage;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenProblem {
    Locked,
    Unreadable,
}

pub fn open(path: &Path) -> Result<Pdf, OpenProblem> {
    let data = fs::read(path).map_err(|_| OpenProblem::Unreadable)?;
    let pdf = Pdf::new(data).map_err(|error| match error {
        LoadPdfError::Decryption(_) => OpenProblem::Locked,
        LoadPdfError::Invalid => OpenProblem::Unreadable,
    })?;
    if pdf.pages().is_empty() { Err(OpenProblem::Unreadable) } else { Ok(pdf) }
}

/// Draws one page so that its longer side is `longest_side` pixels.
pub fn draw_page(pdf: &Pdf, index: usize, longest_side: f32) -> Option<ColorImage> {
    let page = pdf.pages().get(index)?;
    let (width, height) = page.render_dimensions();
    let longest = width.max(height);
    if !longest.is_finite() || longest <= 0.0 {
        return None;
    }
    let scale = longest_side / longest;
    // A page can be so narrow that a side would round down to nothing.
    let settings =
        PixmapSettings { x_scale: scale.max(1.0 / width), y_scale: scale.max(1.0 / height), bg_color: WHITE };
    let picture = render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &settings,
    );
    let size = [usize::from(picture.width()), usize::from(picture.height())];
    Some(ColorImage::from_rgba_premultiplied(size, picture.data_as_u8_slice()))
}
