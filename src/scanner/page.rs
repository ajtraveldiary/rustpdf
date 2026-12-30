//! Stores scanned pages as files, small enough to keep many of them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use image::{DynamicImage, GrayImage, ImageError, ImageFormat, Luma};
use jpeg_encoder::ColorType;

use super::{ColorMode, Picture, ScanError};
use crate::pdf::pictures::{jpeg, rgb_jpeg};

/// High enough that small print stays clear.
const JPEG_QUALITY: u8 = 88;
/// Anything lighter becomes white in black and white.
const MIDDLE_GRAY: u8 = 128;

/// A page that was scanned: a JPG, or a PNG if it is black and white.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedPage {
    pub path: PathBuf,
    /// In pixels.
    pub width: u32,
    pub height: u32,
    pub dots_per_inch: u32,
    pub color: ColorMode,
}

/// Stores a page in `folder`. Scanners that can't do a colour mode themselves send another one, so it is
/// made sure of here.
pub fn save_page(
    picture: &Picture,
    color: ColorMode,
    folder: &Path,
    number: usize,
) -> Result<ScannedPage, ScanError> {
    let page = image::load_from_memory_with_format(&picture.bmp, ImageFormat::Bmp)
        .map_err(|_| ScanError::Unreadable)?;
    let (width, height) = (page.width(), page.height());
    if width == 0 || height == 0 || picture.dots_per_inch == 0 {
        return Err(ScanError::Unreadable);
    }
    let path = |ending| folder.join(format!("Scan {number}.{ending}"));
    let path = match color {
        ColorMode::Color => write(path("jpg"), rgb_jpeg(&page.into_rgb8(), JPEG_QUALITY))?,
        ColorMode::Gray => {
            let gray = page.into_luma8();
            write(path("jpg"), jpeg(&gray, (width, height), ColorType::Luma, JPEG_QUALITY))?
        }
        ColorMode::BlackAndWhite => {
            let path = path("png");
            black_and_white(page).save_with_format(&path, ImageFormat::Png).map_err(storing)?;
            path
        }
    };
    Ok(ScannedPage { path, width, height, dots_per_inch: picture.dots_per_inch, color })
}

fn write(path: PathBuf, data: Option<Vec<u8>>) -> Result<PathBuf, ScanError> {
    fs::write(&path, data.ok_or(ScanError::Unreadable)?).map_err(ScanError::Store)?;
    Ok(path)
}

fn storing(error: ImageError) -> ScanError {
    match error {
        ImageError::IoError(error) => ScanError::Store(error),
        other => ScanError::Store(io::Error::other(other)),
    }
}

fn black_and_white(page: DynamicImage) -> GrayImage {
    let gray = page.into_luma8();
    let pure = |Luma([light]): &Luma<u8>| Luma([if *light < MIDDLE_GRAY { 0 } else { u8::MAX }]);
    GrayImage::from_fn(gray.width(), gray.height(), |x, y| pure(gray.get_pixel(x, y)))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{Rgb, RgbImage};
    use tempfile::TempDir;

    use super::*;

    fn picture(page: impl Into<DynamicImage>) -> Picture {
        let mut bmp = Cursor::new(Vec::new());
        page.into().write_to(&mut bmp, ImageFormat::Bmp).unwrap();
        Picture { bmp: bmp.into_inner(), dots_per_inch: 100 }
    }

    #[test]
    fn a_page_is_stored_in_the_colours_that_were_asked_for() {
        let dir = TempDir::new().unwrap();
        let red = picture(RgbImage::from_pixel(30, 20, Rgb([200, 20, 20])));

        for (number, color, name, has_color) in [
            (1, ColorMode::Color, "Scan 1.jpg", true),
            (2, ColorMode::Gray, "Scan 2.jpg", false),
            (3, ColorMode::BlackAndWhite, "Scan 3.png", false),
        ] {
            let page = save_page(&red, color, dir.path(), number).unwrap();

            assert_eq!(page.path, dir.path().join(name));
            assert_eq!((page.width, page.height, page.dots_per_inch), (30, 20, 100));
            assert_eq!(image::open(&page.path).unwrap().color().has_color(), has_color, "{color:?}");
        }
        let pure = image::open(dir.path().join("Scan 3.png")).unwrap().into_luma8();
        assert!(pure.pixels().all(|pixel| pixel.0 == [0]));
    }

    #[test]
    fn a_page_that_was_cut_off_is_refused() {
        let dir = TempDir::new().unwrap();
        let whole = picture(GrayImage::new(30, 20));
        let page = Picture { bmp: whole.bmp[..40].to_vec(), ..whole };

        let result = save_page(&page, ColorMode::Gray, dir.path(), 1);

        assert!(matches!(result, Err(ScanError::Unreadable)), "{result:?}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
