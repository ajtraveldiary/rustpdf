//! Encoding pictures.

use image::RgbImage;
use jpeg_encoder::{ColorType, Encoder};

/// `None` if the picture is too large for a JPEG, which allows 65,535 pixels on a side.
pub fn jpeg(pixels: &[u8], (width, height): (u32, u32), color: ColorType, quality: u8) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut encoder = Encoder::new(&mut data, quality);
    encoder.set_optimized_huffman_tables(true);
    encoder.encode(pixels, width.try_into().ok()?, height.try_into().ok()?, color).ok()?;
    Some(data)
}

pub fn rgb_jpeg(picture: &RgbImage, quality: u8) -> Option<Vec<u8>> {
    jpeg(picture, picture.dimensions(), ColorType::Rgb, quality)
}
