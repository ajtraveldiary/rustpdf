//! Compress real PDFs and look at what became of their pictures.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{TestPdf, page_text};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::{Rgb, RgbImage};
use jpeg_encoder::{ColorType, Encoder};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use tempfile::TempDir;
use toolkit::pdf::{IfTaken, PdfError, Progress};
use toolkit::tools::compress_pdf::{CompressReport, Level, compress};

const WIDTH: u32 = 1200;
const HEIGHT: u32 = 900;

/// Smooth, with some grain, like a photo.
fn photo() -> RgbImage {
    RgbImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let grain = ((x * 7919 + y * 104_729) % 23) as u8;
        Rgb([(x * 200 / WIDTH) as u8 + grain, (y * 200 / HEIGHT) as u8 + grain, 90 + grain])
    })
}

fn picture_dict(space: impl Into<Object>, filter: &str) -> Dictionary {
    dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(WIDTH), "Height" => i64::from(HEIGHT),
        "ColorSpace" => space.into(), "BitsPerComponent" => 8, "Filter" => filter,
    }
}

fn jpeg(pixels: &[u8], color: ColorType) -> Vec<u8> {
    let mut data = Vec::new();
    Encoder::new(&mut data, 95).encode(pixels, WIDTH as u16, HEIGHT as u16, color).unwrap();
    data
}

fn jpeg_photo() -> Stream {
    Stream::new(picture_dict("DeviceRGB", "DCTDecode"), jpeg(&photo(), ColorType::Rgb))
}

/// A PDF whose pages draw `content`, with `picture` under the name `P`.
fn showing(picture: Stream, contents: &[&str]) -> (TestPdf, ObjectId) {
    let mut pdf = TestPdf::with_pages(&vec!["Words"; contents.len()]);
    let id = pdf.doc.add_object(picture);
    for (page, content) in contents.iter().enumerate() {
        show(&mut pdf, page, id, content);
    }
    (pdf, id)
}

fn show(pdf: &mut TestPdf, page: usize, id: ObjectId, content: &str) {
    let resources = dictionary! { "XObject" => dictionary! { "P" => id } };
    let content = pdf.doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let page = pdf.page_mut(page);
    page.set("Resources", resources);
    page.set("Contents", content);
}

fn run(dir: &TempDir, pdf: &mut TestPdf, level: Level) -> Result<(PathBuf, CompressReport), PdfError> {
    let input = pdf.save(dir.path(), "original.pdf");
    let output = dir.path().join("small.pdf");
    let report = compress(&input, level, &output, IfTaken::Refuse, &Progress::default())?;
    assert_eq!(report.before, fs::metadata(&input).unwrap().len());
    assert_eq!(report.after, fs::metadata(&output).unwrap().len());
    Ok((output, report))
}

fn picture_size(pdf: &Path) -> (i64, i64) {
    let doc = Document::load(pdf).unwrap();
    let pictures = doc.objects.values().filter_map(|object| object.as_stream().ok());
    let mut sizes = pictures.filter_map(|stream| {
        let number = |key: &[u8]| stream.dict.get(key).and_then(Object::as_i64).ok();
        Some((number(b"Width")?, number(b"Height")?))
    });
    sizes.next().unwrap()
}

fn drawn(pdf: &Path) -> Vec<u8> {
    let pdf = Pdf::new(fs::read(pdf).unwrap()).unwrap();
    let page = &pdf.pages()[0];
    let settings = PixmapSettings::default();
    render(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &settings)
        .data_as_u8_slice()
        .to_vec()
}

#[test]
fn a_photo_keeps_only_the_pixels_that_can_be_seen() {
    for (level, size) in
        [(Level::Small, (400, 300)), (Level::Balanced, (600, 450)), (Level::Sharp, (880, 660))]
    {
        let dir = TempDir::new().unwrap();
        // Four by three inches.
        let (mut pdf, _) = showing(jpeg_photo(), &["q 288 0 0 216 50 50 cm /P Do Q"]);

        let (output, report) = run(&dir, &mut pdf, level).unwrap();

        assert_eq!(picture_size(&output), size, "{level:?}");
        assert!(report.after * 2 < report.before, "{level:?}: {} of {}", report.after, report.before);
        let (before, after) = (drawn(&dir.path().join("original.pdf")), drawn(&output));
        let difference: u64 = before.iter().zip(&after).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        assert!(difference / (before.len() as u64) < 4, "{level:?} looks the same");
    }
}

#[test]
fn the_largest_place_a_picture_is_shown_at_counts() {
    let dir = TempDir::new().unwrap();
    let contents =
        ["q 72 0 0 54 0 0 cm /P Do Q", "q 0 360 -270 0 300 0 cm /P Do Q", "q 72 0 0 54 0 0 cm /P Do Q"];
    let (mut pdf, _) = showing(jpeg_photo(), &contents);

    let (output, _) = run(&dir, &mut pdf, Level::Balanced).unwrap();

    assert_eq!(picture_size(&output), (750, 563), "five inches wide on the page where it lies on its side");
}

#[test]
fn finds_pictures_inside_other_drawings() {
    let dir = TempDir::new().unwrap();
    let (mut pdf, picture) = showing(jpeg_photo(), &[""]);
    let form = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "Matrix" => vec![2.into(), 0.into(), 0.into(), 2.into(), 0.into(), 0.into()],
        "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "P" => picture } },
    };
    let form = pdf.doc.add_object(Stream::new(form, b"q 72 0 0 54 0 0 cm /P Do Q".to_vec()));
    show(&mut pdf, 0, form, "q 2 0 0 2 0 0 cm /P Do Q");

    let (output, _) = run(&dir, &mut pdf, Level::Balanced).unwrap();

    assert_eq!(picture_size(&output), (600, 450), "one inch, doubled twice");
}

#[test]
fn a_drawing_that_contains_itself_does_not_go_on_forever() {
    let dir = TempDir::new().unwrap();
    let (mut pdf, picture) = showing(jpeg_photo(), &[""]);
    let form = pdf.doc.new_object_id();
    let drawings = dictionary! { "P" => picture, "F" => form };
    let dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "Resources" => dictionary! { "XObject" => drawings },
    };
    // Each level draws itself many times over.
    let content = format!("{} q 288 0 0 216 0 0 cm /P Do Q", "/F Do ".repeat(20));
    pdf.doc.objects.insert(form, Stream::new(dict, content.into_bytes()).into());
    show(&mut pdf, 0, form, "/P Do");

    let (output, _) = run(&dir, &mut pdf, Level::Balanced).unwrap();

    assert_eq!(picture_size(&output), (600, 450));
}

#[test]
fn leaves_pictures_alone_that_would_come_out_wrong() {
    let samples = |colors: usize| vec![120; (WIDTH * HEIGHT) as usize * colors];
    let with = |key: &str, value: Object| {
        let mut picture = jpeg_photo();
        picture.dict.set(key, value);
        picture
    };
    let palette: Object =
        vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), Object::string_literal("abcdef")].into();
    let pictures = [
        ("inverted", with("Decode", [1, 0, 1, 0, 1, 0].map(Object::from).to_vec().into())),
        ("see-through colour", with("Mask", [0, 9, 0, 9, 0, 9].map(Object::from).to_vec().into())),
        ("unknown filter", with("Filter", "JPXDecode".into())),
        ("palette", Stream::new(picture_dict(palette, "DCTDecode"), jpeg(&samples(1), ColorType::Luma))),
        ("ink", Stream::new(picture_dict("DeviceCMYK", "DCTDecode"), jpeg(&samples(4), ColorType::Cmyk))),
        (
            "not as stated",
            Stream::new(picture_dict("DeviceRGB", "DCTDecode"), jpeg(&samples(4), ColorType::Cmyk)),
        ),
        ("cut off", Stream::new(picture_dict("DeviceRGB", "FlateDecode"), b"nothing".to_vec())),
    ];
    for (what, picture) in pictures {
        let dir = TempDir::new().unwrap();
        let content = picture.content.clone();
        let (mut pdf, _) = showing(picture, &["q 72 0 0 54 0 0 cm /P Do Q"]);
        // Something that does get smaller, so that there is a result to look at.
        pdf.doc.add_object(dictionary! {});
        let filler = Stream::new(Dictionary::new(), vec![b' '; content.len() + 90_000]);
        let filler = pdf.doc.add_object(filler);
        pdf.catalog_mut().set("Metadata", filler);

        let (output, _) = run(&dir, &mut pdf, Level::Small).unwrap();

        let doc = Document::load(&output).unwrap();
        let is_same = |object: &Object| object.as_stream().is_ok_and(|stream| stream.content == content);
        assert!(doc.objects.values().any(is_same), "{what}");
    }
}

#[test]
fn see_through_pictures_stay_see_through() {
    let dir = TempDir::new().unwrap();
    let mut picture = jpeg_photo();
    let (mut pdf, _) = {
        let mut mask = picture_dict("DeviceGray", "FlateDecode");
        mask.remove(b"Filter");
        let (mut pdf, id) = showing(Stream::new(mask, vec![77; (WIDTH * HEIGHT) as usize]), &[""]);
        picture.dict.set("SMask", id);
        let picture = pdf.doc.add_object(picture);
        show(&mut pdf, 0, picture, "q 288 0 0 216 0 0 cm /P Do Q");
        (pdf, id)
    };

    let (output, _) = run(&dir, &mut pdf, Level::Balanced).unwrap();

    let doc = Document::load(&output).unwrap();
    let picture = doc.objects.values().filter_map(|object| object.as_stream().ok());
    let picture = picture.into_iter().find(|stream| stream.dict.has(b"SMask")).unwrap();
    assert_eq!(picture.dict.get(b"Width").unwrap().as_i64().unwrap(), 600);
    let mask = common::resolve(&doc, picture.dict.get(b"SMask").unwrap()).as_stream().unwrap();
    assert!(mask.get_plain_content().unwrap().iter().all(|alpha| *alpha == 77));
}

#[test]
fn text_is_kept() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["First", "Second"]);
    let filler = pdf.doc.add_object(Stream::new(Dictionary::new(), vec![b' '; 90_000]));
    pdf.catalog_mut().set("Metadata", filler);

    let (output, report) = run(&dir, &mut pdf, Level::Small).unwrap();

    let doc = Document::load(output).unwrap();
    assert_eq!([page_text(&doc, 1), page_text(&doc, 2)], ["First", "Second"]);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

#[test]
fn nothing_is_saved_when_it_would_not_get_smaller() {
    let dir = TempDir::new().unwrap();
    let (mut pdf, _) = showing(jpeg_photo(), &["q 288 0 0 216 50 50 cm /P Do Q"]);
    let (small, _) = run(&dir, &mut pdf, Level::Balanced).unwrap();
    let output = dir.path().join("smaller.pdf");

    let error =
        compress(&small, Level::Balanced, &output, IfTaken::Refuse, &Progress::default()).unwrap_err();

    assert!(matches!(error, PdfError::AlreadySmall { .. }), "{error}");
    assert!(!output.exists());
}

#[test]
fn a_picture_that_a_comment_shows_too_keeps_its_pixels() {
    let dir = TempDir::new().unwrap();
    let (mut pdf, picture) = showing(jpeg_photo(), &["q 36 0 0 27 0 0 cm /P Do Q"]);
    let look = dictionary! {
        "Type" => "XObject", "Subtype" => "Form",
        "Resources" => dictionary! { "XObject" => dictionary! { "P" => picture } },
    };
    let look = pdf.doc.add_object(Stream::new(look, b"q 500 0 0 375 0 0 cm /P Do Q".to_vec()));
    let stamp = dictionary! { "Type" => "Annot", "Subtype" => "Stamp", "AP" => dictionary! { "N" => look } };
    let stamp = pdf.doc.add_object(stamp);
    pdf.page_mut(0).set("Annots", vec![stamp.into()]);

    let (output, _) = run(&dir, &mut pdf, Level::Small).unwrap();

    assert_eq!(picture_size(&output), (1200, 900));
}

#[test]
fn says_when_part_of_a_page_was_lost() {
    let dir = TempDir::new().unwrap();
    let (mut pdf, _) = showing(jpeg_photo(), &["q 288 0 0 216 0 0 cm /P Do Q"]);
    let missing = pdf.doc.new_object_id();
    pdf.page_mut(0).set("Contents", vec![missing.into()]);
    let filler = pdf.doc.add_object(Stream::new(Dictionary::new(), vec![b' '; 900_000]));
    pdf.catalog_mut().set("Metadata", filler);

    let (_, report) = run(&dir, &mut pdf, Level::Balanced).unwrap();

    assert!(
        report.warnings.iter().any(|warning| warning.contains("part of page 1")),
        "{:?}",
        report.warnings
    );
}
