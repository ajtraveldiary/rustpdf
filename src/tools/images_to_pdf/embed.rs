//! Turns a picture file into the objects that show it in a PDF.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::error::{LimitError, LimitErrorKind};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageReader,
    ImageResult,
};
use lopdf::{Dictionary, Object, Stream, dictionary};

use crate::pdf::PdfError;
use crate::pdf::jpeg;
use crate::pdf::output::file_name;
use crate::pdf::pictures::rgb_jpeg;
use crate::pdf::workers::LargeWork;

/// For the few JPEGs that a PDF can't hold as they are.
const JPEG_QUALITY: u8 = 92;
/// Pictures that unpack to more than this could use up the memory.
const MOST_BYTES: usize = 1_000_000_000;
const PNG_SIGNATURE_LENGTH: usize = 8;

pub struct Embedded {
    pub image: Stream,
    /// How see-through each pixel is.
    pub mask: Option<Stream>,
    /// What the colours mean exactly.
    pub profile: Option<Vec<u8>>,
    pub orientation: Orientation,
    /// In pixels, as the image is stored.
    pub width: u32,
    pub height: u32,
}

impl Embedded {
    pub fn is_gray(&self) -> bool {
        self.image.dict.get(b"ColorSpace").and_then(Object::as_name).is_ok_and(|name| name == b"DeviceGray")
    }
}

pub fn embed(path: &Path, large: &LargeWork) -> Result<Embedded, PdfError> {
    read(path, large).map_err(|source| PdfError::UnreadablePicture { file: file_name(path), source })
}

fn read(path: &Path, large: &LargeWork) -> ImageResult<Embedded> {
    let data = fs::read(path).map_err(ImageError::IoError)?;
    let reader = ImageReader::new(Cursor::new(&data)).with_guessed_format()?;
    let is_jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let profile = decoder.icc_profile()?;
    let (width, height) = decoder.dimensions();

    let as_it_is = jpeg::without_metadata(&data).filter(|jpeg| (jpeg.width, jpeg.height) == (width, height));
    let (image, mask) = match as_it_is {
        Some(jpeg) => (jpeg_stream(jpeg.data, (width, height), jpeg.is_gray), None),
        None => {
            let bytes = usize::try_from(decoder.total_bytes()).unwrap_or(usize::MAX);
            if bytes > MOST_BYTES {
                return Err(ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory)));
            }
            let _turn = large.wait_turn(bytes);
            let picture = DynamicImage::from_decoder(decoder)?;
            match is_jpeg.then(|| rgb_jpeg(&picture.to_rgb8(), JPEG_QUALITY)).flatten() {
                Some(jpeg) => (jpeg_stream(jpeg, (width, height), false), None),
                None => exact_streams(&picture)?,
            }
        }
    };
    let embedded = Embedded { image, mask, profile: None, orientation, width, height };
    let expected: &[u8] = if embedded.is_gray() { b"GRAY" } else { b"RGB " };
    let profile = profile.filter(|profile| profile.get(16..20) == Some(expected));
    Ok(Embedded { profile, ..embedded })
}

fn jpeg_stream(data: Vec<u8>, size: (u32, u32), is_gray: bool) -> Stream {
    let mut dict = image_dict(size, is_gray);
    dict.set("Filter", "DCTDecode");
    Stream::new(dict, data).with_compression(false)
}

/// The picture without any loss, and how see-through it is.
fn exact_streams(picture: &DynamicImage) -> ImageResult<(Stream, Option<Stream>)> {
    let size = (picture.width(), picture.height());
    let image = if picture.color().has_color() {
        exact_stream(&picture.to_rgb8(), size, false)?
    } else {
        exact_stream(&picture.to_luma8(), size, true)?
    };
    if !picture.color().has_alpha() {
        return Ok((image, None));
    }
    let alpha: Vec<u8> = picture.to_rgba8().pixels().map(|pixel| pixel.0[3]).collect();
    let is_solid = alpha.iter().all(|alpha| *alpha == u8::MAX);
    let mask = if is_solid { None } else { Some(exact_stream(&alpha, size, true)?) };
    Ok((image, mask))
}

/// PDFs can hold the same packed pixels as a PNG file, which are far smaller than plainly packed ones.
fn exact_stream(pixels: &[u8], (width, height): (u32, u32), is_gray: bool) -> ImageResult<Stream> {
    let mut png = Vec::new();
    let color = if is_gray { ExtendedColorType::L8 } else { ExtendedColorType::Rgb8 };
    PngEncoder::new_with_quality(&mut png, CompressionType::Default, FilterType::Adaptive)
        .write_image(pixels, width, height, color)?;
    let mut dict = image_dict((width, height), is_gray);
    dict.set("Filter", "FlateDecode");
    let layout = dictionary! {
        "Predictor" => 15, "Colors" => if is_gray { 1 } else { 3 },
        "BitsPerComponent" => 8, "Columns" => i64::from(width),
    };
    dict.set("DecodeParms", layout);
    Ok(Stream::new(dict, packed_pixels(&png)).with_compression(false))
}

/// The contents of the `IDAT` chunks. Each chunk is a length, a name, that many bytes and a checksum.
fn packed_pixels(png: &[u8]) -> Vec<u8> {
    let mut packed = Vec::new();
    let mut rest = &png[PNG_SIGNATURE_LENGTH..];
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        let Some((name, after)) = after.split_first_chunk::<4>() else { break };
        let (Some(contents), Some(next)) = (after.get(..length), after.get(length + 4..)) else { break };
        if name == b"IDAT" {
            packed.extend(contents);
        }
        rest = next;
    }
    packed
}

fn image_dict((width, height): (u32, u32), is_gray: bool) -> Dictionary {
    dictionary! {
        "Type" => "XObject", "Subtype" => "Image",
        "Width" => i64::from(width), "Height" => i64::from(height),
        "ColorSpace" => if is_gray { "DeviceGray" } else { "DeviceRGB" },
        "BitsPerComponent" => 8,
    }
}
