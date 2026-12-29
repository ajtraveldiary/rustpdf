//! Makes one picture in a PDF smaller.

use image::imageops::{FilterType, resize};
use image::{DynamicImage, GrayImage, ImageFormat, RgbImage};
use jpeg_encoder::ColorType;
use lopdf::{Document, Object, Stream};

use super::uses::Size;
use crate::pdf::jpeg::without_metadata;
use crate::pdf::objects::{entry, resolve};
use crate::pdf::pictures::{jpeg, rgb_jpeg};
use crate::pdf::workers::LargeWork;

const POINTS_PER_INCH: f32 = 72.0;
/// Some files draw a picture at no size at all.
const SMALLEST_SIZE: f32 = 8.0;
/// Removing fewer pixels than this only makes a picture softer.
const WORTHWHILE_SCALE: f32 = 0.85;
/// How small a new picture must be, compared to the old one, to be worth losing quality for.
const WORTHWHILE_FROM_JPEG: f32 = 0.85;
/// Pictures stored without loss are often drawings with sharp edges, which suffer more.
const WORTHWHILE_FROM_EXACT: f32 = 0.6;
/// Larger ones are left as they are, to not run out of memory.
const MOST_BYTES: usize = 600_000_000;
const EXACT_FILTERS: [&[u8]; 5] =
    [b"FlateDecode", b"LZWDecode", b"RunLengthDecode", b"ASCII85Decode", b"ASCIIHexDecode"];

#[derive(Debug, Clone, Copy)]
pub struct Quality {
    pub dots_per_inch: f32,
    pub jpeg: u8,
}

/// A smaller stream for the picture, or `None` if it is best left as it is.
pub fn shrink(
    doc: &Document,
    stream: &Stream,
    shown: Size,
    quality: Quality,
    large: &LargeWork,
) -> Option<Stream> {
    let layout = layout(doc, stream).filter(|_| !depends_on_its_pixels(doc, stream))?;
    let bytes = (layout.width as usize).checked_mul(layout.height as usize)?.checked_mul(layout.colors)?;
    if bytes > MOST_BYTES {
        return None;
    }
    let _turn = large.wait_turn(bytes);
    let old = if layout.is_jpeg { read_jpeg(stream, &layout) } else { read_exact(stream, &layout, bytes) }?;
    let new = fit(old, shown, quality.dots_per_inch);
    let data = match &new {
        DynamicImage::ImageLuma8(gray) => jpeg(gray, gray.dimensions(), ColorType::Luma, quality.jpeg)?,
        _ => rgb_jpeg(&new.to_rgb8(), quality.jpeg)?,
    };
    let worthwhile = if layout.is_jpeg { WORTHWHILE_FROM_JPEG } else { WORTHWHILE_FROM_EXACT };
    if data.len() as f32 > stream.content.len() as f32 * worthwhile {
        return None;
    }
    let mut dict = stream.dict.clone();
    dict.set("Width", i64::from(new.width()));
    dict.set("Height", i64::from(new.height()));
    dict.set("Filter", "DCTDecode");
    dict.remove(b"DecodeParms");
    dict.remove(b"Decode");
    Some(Stream::new(dict, data).with_compression(false))
}

/// Removes the pixels that could not be seen at the size the picture is shown.
fn fit(picture: DynamicImage, shown: Size, dots_per_inch: f32) -> DynamicImage {
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let needed = |points: f32| points.max(SMALLEST_SIZE) / POINTS_PER_INCH * dots_per_inch;
    let scale = (needed(shown.0) / width).max(needed(shown.1) / height);
    if scale > WORTHWHILE_SCALE {
        return picture;
    }
    let (width, height) = ((width * scale).round().max(1.0) as u32, (height * scale).round().max(1.0) as u32);
    match &picture {
        DynamicImage::ImageLuma8(gray) => resize(gray, width, height, FilterType::CatmullRom).into(),
        _ => resize(&picture.to_rgb8(), width, height, FilterType::CatmullRom).into(),
    }
}

/// How the pixels of a picture are stored.
struct Layout {
    width: u32,
    height: u32,
    /// One for gray and three for red, green and blue.
    colors: usize,
    is_jpeg: bool,
}

/// `None` unless the pixels are plain gray or red, green and blue.
fn layout(doc: &Document, stream: &Stream) -> Option<Layout> {
    let number = |key: &[u8]| entry(doc, &stream.dict, key)?.as_i64().ok();
    if number(b"BitsPerComponent") != Some(8) {
        return None;
    }
    Some(Layout {
        width: number(b"Width")?.try_into().ok()?,
        height: number(b"Height")?.try_into().ok()?,
        colors: color_count(doc, entry(doc, &stream.dict, b"ColorSpace")?)?,
        is_jpeg: is_jpeg(stream)?,
    })
}

/// `None` if the pixels are stored in a way that can't be read here.
fn is_jpeg(stream: &Stream) -> Option<bool> {
    let dict = &stream.dict;
    // Filters that have to be looked up elsewhere would be missed, and the pixels read as something else.
    if [b"Filter".as_slice(), b"DecodeParms"].iter().any(|key| dict.get(key).is_ok_and(has_references)) {
        return None;
    }
    if !dict.has(b"Filter") {
        return Some(false);
    }
    let filters = stream.filters().ok()?;
    if filters == [b"DCTDecode"] {
        return (!dict.has(b"DecodeParms")).then_some(true);
    }
    filters.iter().all(|filter| EXACT_FILTERS.contains(filter)).then_some(false)
}

/// Whether it would look wrong with other pixels, or with slightly other colours.
fn depends_on_its_pixels(doc: &Document, stream: &Stream) -> bool {
    let is_stencil =
        entry(doc, &stream.dict, b"ImageMask").is_some_and(|value| value.as_bool().unwrap_or(true));
    // This makes certain colours, or the pixels of another picture, see-through.
    let has_mask = entry(doc, &stream.dict, b"Mask").is_some();
    is_stencil || has_mask || has_blended_mask(doc, stream) || !has_usual_range(doc, stream)
}

fn read_jpeg(stream: &Stream, layout: &Layout) -> Option<DynamicImage> {
    // The picture may differ from what the PDF says about it, such as having four colours.
    let found = without_metadata(&stream.content)?;
    let colors = if found.is_gray { 1 } else { 3 };
    if (found.width, found.height, colors) != (layout.width, layout.height, layout.colors) {
        return None;
    }
    image::load_from_memory_with_format(&stream.content, ImageFormat::Jpeg).ok()
}

fn read_exact(stream: &Stream, layout: &Layout, length: usize) -> Option<DynamicImage> {
    let &Layout { width, height, colors, .. } = layout;
    // Some programs end the data with a line break.
    let mut data = stream.decompressed_content_with_limit(length + 2).ok()?;
    if data.len() < length {
        return None;
    }
    data.truncate(length);
    match colors {
        1 => Some(GrayImage::from_raw(width, height, data)?.into()),
        _ => Some(RgbImage::from_raw(width, height, data)?.into()),
    }
}

fn has_references(object: &Object) -> bool {
    match object {
        Object::Reference(_) => true,
        Object::Array(items) => items.iter().any(has_references),
        Object::Dictionary(dict) => dict.iter().any(|(_, value)| has_references(value)),
        _ => false,
    }
}

/// `None` for spaces where a JPEG would change the colours.
fn color_count(doc: &Document, space: &Object) -> Option<usize> {
    if let Ok(name) = space.as_name() {
        return match name {
            b"DeviceGray" => Some(1),
            b"DeviceRGB" => Some(3),
            _ => None,
        };
    }
    let [kind, profile] = space.as_array().ok()?.as_slice() else { return None };
    if resolve(doc, kind)?.as_name().ok()? != b"ICCBased" {
        return None;
    }
    let profile = resolve(doc, profile)?.as_stream().ok()?;
    match entry(doc, &profile.dict, b"N")?.as_i64().ok()? {
        1 => Some(1),
        3 => Some(3),
        _ => None,
    }
}

/// Whether zero is dark and 255 is light, as usual.
fn has_usual_range(doc: &Document, stream: &Stream) -> bool {
    let Some(range) = entry(doc, &stream.dict, b"Decode") else { return true };
    let usual = |pair: &[Object]| matches!(pair, [low, high] if low.as_float().ok() == Some(0.0) && high.as_float().ok() == Some(1.0));
    range.as_array().is_ok_and(|range| range.chunks(2).all(usual))
}

/// A mask that was already mixed into the colours must keep the same pixels as the picture.
fn has_blended_mask(doc: &Document, stream: &Stream) -> bool {
    let mask = entry(doc, &stream.dict, b"SMask").and_then(|mask| mask.as_stream().ok());
    mask.is_some_and(|mask| mask.dict.has(b"Matte"))
}
