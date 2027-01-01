//! Makes a page of a PDF from a scan.

use std::fs;

use image::{GrayImage, ImageError};
use lopdf::{Dictionary, ObjectId, Stream, dictionary};

use crate::pdf::merger::Merger;
use crate::pdf::output::file_name;
use crate::pdf::{PdfError, Turn};
use crate::scanner::{ColorMode, ScannedPage};

const POINTS_PER_INCH: f32 = 72.0;
/// Anything lighter is white.
const MIDDLE_GRAY: u8 = 128;

/// Adds a page as large as the paper that was scanned.
pub fn add_scan(merger: &mut Merger, page: &ScannedPage, turn: Turn) -> Result<ObjectId, PdfError> {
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
