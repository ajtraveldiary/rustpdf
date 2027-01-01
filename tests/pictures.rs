//! Pictures to PDF and back, checked by drawing the pages.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{TestPdf, encrypted, page_dict};
use hayro::hayro_syntax::Pdf;
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage, Rgba, RgbaImage};
use jpeg_encoder::{ColorType, Encoder};
use lopdf::{Document, Object};
use tempfile::TempDir;
use toolkit::pdf::{IfTaken, PdfError, Progress};
use toolkit::tools::images_to_pdf::{PageSize, join_pictures};
use toolkit::tools::pdf_to_images::{Export, Format, export_pages};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;

/// A different colour in each corner, so that any wrong turn shows.
fn corners() -> RgbImage {
    RgbImage::from_fn(WIDTH, HEIGHT, |x, y| match (x < WIDTH / 2, y < HEIGHT / 2) {
        (true, true) => Rgb([220, 30, 30]),
        (false, true) => Rgb([30, 200, 30]),
        (true, false) => Rgb([30, 30, 220]),
        (false, false) => Rgb([230, 230, 30]),
    })
}

/// A JPEG as phones make them: the way it was held and a comment are stored beside the picture.
fn photo(picture: &RgbImage, orientation: Orientation) -> Vec<u8> {
    let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    exif.extend([orientation.to_exif(), 0, 0, 0, 0, 0, 0, 0]);
    exif.extend(b"SECRET place");
    let mut data = Vec::new();
    let mut encoder = Encoder::new(&mut data, 95);
    encoder.add_exif_metadata(&exif).unwrap();
    encoder.encode(picture, WIDTH as u16, HEIGHT as u16, ColorType::Rgb).unwrap();
    data
}

fn write(dir: &TempDir, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, data).unwrap();
    path
}

fn write_png(dir: &TempDir, name: &str, picture: impl Into<DynamicImage>) -> PathBuf {
    let path = dir.path().join(name);
    picture.into().save_with_format(&path, ImageFormat::Png).unwrap();
    path
}

fn join(dir: &TempDir, inputs: &[PathBuf], size: PageSize) -> PathBuf {
    let output = dir.path().join("made.pdf");
    join_pictures(inputs, size, &output, IfTaken::Replace, &Progress::default()).unwrap();
    output
}

fn export(input: &Path, pages: &[usize], format: Format, output: &Path) -> Result<Vec<String>, PdfError> {
    let export = Export { pages: pages.to_vec(), format, dots_per_inch: 150.0, compressed: None };
    export_pages(input, &export, output, IfTaken::Refuse, &Progress::default()).map(|report| report.warnings)
}

/// The first page as it is seen, at 150 dots per inch.
fn seen(dir: &TempDir, pdf: &Path) -> RgbImage {
    let output = dir.path().join("seen.png");
    let _ = fs::remove_file(&output);
    export(pdf, &[0], Format::Png, &output).unwrap();
    image::open(output).unwrap().into_rgb8()
}

/// Compares the middle of each corner, away from the edges where colours blend.
fn assert_same_corners(seen: &RgbImage, expected: &RgbImage, what: &str) {
    assert_eq!(seen.dimensions(), expected.dimensions(), "{what}");
    let (width, height) = seen.dimensions();
    for (x, y) in [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| (width * x / 4, height * y / 4)) {
        let (seen, expected) = (seen.get_pixel(x, y), expected.get_pixel(x, y));
        let is_close = seen.0.iter().zip(expected.0).all(|(seen, expected)| seen.abs_diff(expected) <= 12);
        assert!(is_close, "{what} at {x}, {y}: {seen:?} instead of {expected:?}");
    }
}

fn image_of(doc: &Document) -> &lopdf::Stream {
    let is_image = |stream: &&lopdf::Stream| {
        let is = |key: &[u8]| stream.dict.get(key).is_ok();
        stream.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|kind| kind == b"Image")
            && (is(b"SMask")
                || !stream.dict.get(b"ColorSpace").is_ok_and(|space| *space == "DeviceGray".into()))
    };
    doc.objects.values().filter_map(|object| object.as_stream().ok()).find(is_image).unwrap()
}

// ---- Images to PDF ----

#[test]
fn shows_photos_the_way_they_were_held() {
    let dir = TempDir::new().unwrap();
    for exif in 1..=8 {
        let orientation = Orientation::from_exif(exif).unwrap();
        let input = write(&dir, "photo.jpg", photo(&corners(), orientation));
        let mut expected = DynamicImage::from(corners());
        expected.apply_orientation(orientation);

        let output = join(&dir, &[input], PageSize::Picture);

        assert_same_corners(&seen(&dir, &output), &expected.into_rgb8(), &format!("{orientation:?}"));
    }
}

#[test]
fn keeps_the_quality_of_a_photo_but_not_where_it_was_taken() {
    let dir = TempDir::new().unwrap();
    let original = photo(&corners(), Orientation::NoTransforms);
    let input = write(&dir, "photo.jpg", &original);

    let output = join(&dir, &[input], PageSize::A4);

    let doc = Document::load(output).unwrap();
    let image = image_of(&doc);
    assert_eq!(image.dict.get(b"Filter").unwrap().as_name().unwrap(), b"DCTDecode");
    assert!(!image.content.windows(6).any(|part| part == b"SECRET"));
    let pixels = |data: &[u8]| image::load_from_memory(data).unwrap().into_rgb8();
    assert!(pixels(&image.content) == pixels(&original), "the very same pixels");
}

#[test]
fn keeps_every_pixel_of_a_png() {
    let dir = TempDir::new().unwrap();
    let gray = GrayImage::from_fn(WIDTH, HEIGHT, |x, y| Luma([(x * 2 + y) as u8]));
    let pictures: [DynamicImage; 2] = [corners().into(), gray.into()];

    for picture in pictures {
        let input = write_png(&dir, "drawing.png", picture.clone());

        let output = join(&dir, &[input], PageSize::Picture);

        assert!(seen(&dir, &output) == picture.to_rgb8(), "{:?}", picture.color());
    }
}

#[test]
fn see_through_parts_of_a_png_show_the_paper() {
    let dir = TempDir::new().unwrap();
    let red = |x, _| Rgba([200, 0, 0, if x < WIDTH / 2 { 0 } else { 255 }]);
    let input = write_png(&dir, "logo.png", RgbaImage::from_fn(WIDTH, HEIGHT, red));

    let output = join(&dir, &[input], PageSize::Picture);

    let page = seen(&dir, &output);
    assert_eq!(page.get_pixel(WIDTH / 4, HEIGHT / 2).0, [255, 255, 255]);
    assert_eq!(page.get_pixel(WIDTH * 3 / 4, HEIGHT / 2).0, [200, 0, 0]);
}

#[test]
fn a4_pages_lie_the_way_the_picture_does() {
    let dir = TempDir::new().unwrap();
    let inputs = [
        write(&dir, "wide.jpg", photo(&corners(), Orientation::NoTransforms)),
        write(&dir, "tall.jpg", photo(&corners(), Orientation::Rotate90)),
    ];

    let output = join(&dir, &inputs, PageSize::A4);

    let doc = Document::load(output).unwrap();
    let size = |page| {
        let media_box = page_dict(&doc, page).get(b"MediaBox").unwrap().as_array().unwrap();
        (media_box[2].as_float().unwrap().round(), media_box[3].as_float().unwrap().round())
    };
    assert_eq!([size(1), size(2)], [(842.0, 595.0), (595.0, 842.0)]);
}

#[test]
fn a_damaged_picture_stops_everything_and_is_named() {
    let dir = TempDir::new().unwrap();
    let inputs = [write_png(&dir, "good.png", corners()), write(&dir, "bad.jpg", "not a picture")];
    let output = dir.path().join("made.pdf");

    let error =
        join_pictures(&inputs, PageSize::A4, &output, IfTaken::Refuse, &Progress::default()).unwrap_err();

    assert!(matches!(&error, PdfError::UnreadablePicture { file, .. } if file == "bad.jpg"), "{error}");
    assert!(!output.exists());
}

// ---- PDF to images ----

#[test]
fn saves_one_page_as_one_file() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["One", "Two"]).save(dir.path(), "report.pdf");
    let output = dir.path().join("page.jpg");

    export(&input, &[1], Format::Jpg, &output).unwrap();

    let data = fs::read(output).unwrap();
    assert_eq!(image::guess_format(&data).unwrap(), ImageFormat::Jpeg);
    let page = Pdf::new(fs::read(&input).unwrap()).unwrap().pages()[1].render_dimensions();
    let picture = image::load_from_memory(&data).unwrap();
    assert!((picture.width() as f32 - page.0 * 150.0 / 72.0).abs() <= 1.0, "{}", picture.width());
    assert!(picture.to_luma8().pixels().any(|pixel| pixel.0[0] < 100), "the text is there");
}

#[test]
fn saves_several_pages_in_a_folder_in_order() {
    let dir = TempDir::new().unwrap();
    let input = TestPdf::with_pages(&["Page"; 12]).save(dir.path(), "report.pdf");
    let output = dir.path().join("report pages");

    let warnings = export(&input, &[1, 2, 10], Format::Png, &output).unwrap();

    let mut names: Vec<String> =
        fs::read_dir(output).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["page 02.png", "page 03.png", "page 11.png"]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_huge_page_is_made_less_sharp_and_that_is_said() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["Poster"]);
    pdf.page_mut(0).set("MediaBox", vec![0.into(), 0.into(), 14_000.into(), 200.into()]);
    let input = pdf.save(dir.path(), "poster.pdf");
    let output = dir.path().join("poster.png");
    let export = Export { pages: vec![0], format: Format::Png, dots_per_inch: 300.0, compressed: None };

    let report = export_pages(&input, &export, &output, IfTaken::Refuse, &Progress::default()).unwrap();

    assert!(report.warnings[0].starts_with("Page 1 is very large"), "{report:?}");
    let (width, _) = image::image_dimensions(output).unwrap();
    assert!((29_000..=30_001).contains(&width), "{width}");
}

#[test]
fn a_locked_pdf_makes_no_images() {
    let dir = TempDir::new().unwrap();
    let input = encrypted("letmein").save(dir.path(), "locked.pdf");
    let output = dir.path().join("page.png");

    let error = export(&input, &[0], Format::Png, &output).unwrap_err();

    assert!(matches!(error, PdfError::PasswordRequired { .. }), "{error}");
    assert!(!output.exists());
}
