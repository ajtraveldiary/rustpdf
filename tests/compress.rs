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
use toolkit::pdf::{IfTaken, Part, PdfError, Progress, assemble_every};
use toolkit::tools::compress_pdf::{CompressReport, Goal, Level, compress};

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

fn run(
    dir: &TempDir,
    pdf: &mut TestPdf,
    goal: impl Into<Goal>,
) -> Result<(PathBuf, CompressReport), PdfError> {
    let input = pdf.save(dir.path(), "original.pdf");
    let output = dir.path().join("small.pdf");
    let report = compress(&input, goal.into(), &output, IfTaken::Refuse, &Progress::default())?;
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
        compress(&small, Level::Balanced.into(), &output, IfTaken::Refuse, &Progress::default()).unwrap_err();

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

const KB: u64 = 1024;

/// Two pages that each fill four by three inches with a photo of their own.
fn two_photos() -> TestPdf {
    let content = "q 288 0 0 216 50 50 cm /P Do Q";
    let (mut pdf, _) = showing(jpeg_photo(), &[content, ""]);
    let mut other = photo();
    image::imageops::flip_horizontal_in_place(&mut other);
    let other = Stream::new(picture_dict("DeviceRGB", "DCTDecode"), jpeg(&other, ColorType::Rgb));
    let other = pdf.doc.add_object(other);
    show(&mut pdf, 1, other, content);
    pdf
}

/// How large each page is when Organize PDF saves it on its own, which adds a little of its own.
fn sizes_apart(dir: &TempDir, pdf: &Path) -> Vec<u64> {
    let folder = dir.path().join("apart");
    let whole = [Part::Whole { file: 0 }];
    assemble_every(&[PathBuf::from(pdf)], &whole, 1, &folder, &Progress::default()).unwrap();
    let mut files: Vec<PathBuf> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files.iter().map(|file| fs::metadata(file).unwrap().len()).collect()
}

const FILE_OF_ITS_OWN: u64 = 2 * KB;

#[test]
fn every_page_is_kept_within_the_limit_and_uses_it_well() {
    for limit in [25 * KB, 50 * KB, 100 * KB] {
        let dir = TempDir::new().unwrap();

        let (output, report) = run(&dir, &mut two_photos(), Goal::PerPage(limit)).unwrap();

        assert!(report.largest_page.unwrap() <= limit, "{report:?}");
        for size in sizes_apart(&dir, &output) {
            assert!(size <= limit + FILE_OF_ITS_OWN, "{size} is more than {limit}");
            assert!(size > limit / 2, "{size} leaves over half of {limit} unused");
        }
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    }
}

#[test]
fn a_page_with_little_on_it_does_not_make_room_for_another() {
    let dir = TempDir::new().unwrap();
    let limit = 40 * KB;
    // One photo and nine pages of text, which are far below the limit together.
    let mut contents = vec!["q 288 0 0 216 50 50 cm /P Do Q"];
    contents.extend([""; 9]);
    let (mut pdf, _) = showing(jpeg_photo(), &contents);
    let input = pdf.save(dir.path(), "average.pdf");
    assert!(fs::metadata(input).unwrap().len() < 10 * 100 * KB);

    let (output, report) = run(&dir, &mut pdf, Goal::PerPage(limit)).unwrap();

    assert!(report.after <= limit + FILE_OF_ITS_OWN, "{report:?}");
    assert!(sizes_apart(&dir, &output)[0] <= limit + FILE_OF_ITS_OWN);
}

#[test]
fn only_pages_over_the_limit_lose_detail() {
    let dir = TempDir::new().unwrap();
    let mut pdf = two_photos();
    let small = RgbImage::from_pixel(WIDTH, HEIGHT, Rgb([9, 99, 199]));
    let small = Stream::new(picture_dict("DeviceRGB", "DCTDecode"), jpeg(&small, ColorType::Rgb));
    let content = small.content.clone();
    let small = pdf.doc.add_object(small);
    show(&mut pdf, 1, small, "q 72 0 0 54 50 50 cm /P Do Q");

    let (output, _) = run(&dir, &mut pdf, Goal::PerPage(50 * KB)).unwrap();

    let doc = Document::load(&output).unwrap();
    let is_same = |object: &Object| object.as_stream().is_ok_and(|stream| stream.content == content);
    assert!(doc.objects.values().any(is_same), "the page that was small enough is as it was");
}

#[test]
fn a_list_of_pictures_that_all_pages_share_counts_only_for_what_they_show() {
    let dir = TempDir::new().unwrap();
    let mut pdf = two_photos();
    let photos: Vec<ObjectId> = pdf
        .doc
        .objects
        .iter()
        .filter(|(_, object)| object.as_stream().is_ok_and(|stream| stream.dict.has(b"Width")))
        .map(|(id, _)| *id)
        .collect();
    let shared = dictionary! { "XObject" => dictionary! { "P0" => photos[0], "P1" => photos[1] } };
    let shared = pdf.doc.add_object(shared);
    for (page, photo) in photos.into_iter().enumerate() {
        show(&mut pdf, page, photo, &format!("q 288 0 0 216 50 50 cm /P{page} Do Q"));
        pdf.page_mut(page).set("Resources", shared);
    }

    let (_, report) = run(&dir, &mut pdf, Goal::PerPage(50 * KB)).unwrap();

    assert!(report.largest_page.unwrap() <= 50 * KB && report.after > 50 * KB, "{report:?}");
}

#[test]
fn a_picture_on_several_pages_fits_the_fullest_of_them() {
    let dir = TempDir::new().unwrap();
    let limit = 60 * KB;
    let mut pdf = two_photos();
    let other = common::dict_at(&pdf.doc, pdf.doc.get_dictionary(pdf.pages[0]).unwrap(), "Resources");
    let shared = common::dict_at(&pdf.doc, other, "XObject").get(b"P").unwrap().as_reference().unwrap();
    let both = "q 288 0 0 216 50 50 cm /P Do Q q 288 0 0 216 50 400 cm /Q Do Q";
    let content = pdf.doc.add_object(Stream::new(Dictionary::new(), both.as_bytes().to_vec()));
    let page = pdf.page_mut(1);
    page.set("Contents", content);
    let resources = page.get_mut(b"Resources").unwrap().as_dict_mut().unwrap();
    resources.get_mut(b"XObject").unwrap().as_dict_mut().unwrap().set("Q", shared);

    let (output, report) = run(&dir, &mut pdf, Goal::PerPage(limit)).unwrap();

    assert!(report.largest_page.unwrap() <= limit, "{report:?}");
    assert!(sizes_apart(&dir, &output).iter().all(|size| *size <= limit + FILE_OF_ITS_OWN));
}

#[test]
fn a_font_that_all_pages_share_is_divided_among_them() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["Words"; 10]);
    // Noise can't be packed any tighter.
    let mut seed = 1u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as u8
    };
    let noise: Vec<u8> = (0..100_000).map(|_| next()).collect();
    let file = pdf.doc.add_object(Stream::new(Dictionary::new(), noise));
    let font = pdf.doc.add_object(dictionary! { "Type" => "FontDescriptor", "FontFile" => file });
    let fonts = dictionary! { "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier", "FontDescriptor" => font } };
    let resources = dictionary! { "Font" => fonts };
    pdf.doc.get_dictionary_mut(pdf.pages_root).unwrap().set("Resources", resources);

    let error = run(&dir, &mut pdf, Goal::PerPage(20 * KB)).unwrap_err();

    assert!(matches!(error, PdfError::WithinLimit { .. }), "{error}");
}

#[test]
fn pictures_are_left_alone_when_packing_the_rest_is_enough() {
    let dir = TempDir::new().unwrap();
    let mut pdf = two_photos();
    let filler = pdf.doc.add_object(Stream::new(Dictionary::new(), vec![b' '; 900_000]));
    pdf.catalog_mut().set("Metadata", filler);
    let pictures = 2 * jpeg_photo().content.len() as u64;

    let (output, _) = run(&dir, &mut pdf, Goal::PerPage(pictures / 2 + 20 * KB)).unwrap();

    assert_eq!(picture_size(&output), (i64::from(WIDTH), i64::from(HEIGHT)));
}

#[test]
fn says_when_a_size_per_page_is_out_of_reach() {
    let dir = TempDir::new().unwrap();

    let (output, report) = run(&dir, &mut two_photos(), Goal::PerPage(KB)).unwrap();

    assert!(output.exists() && report.after * 2 < report.before, "still as small as it gets");
    assert!(
        report.warnings.iter().any(|warning| warning.contains("2 pages still take more than the 1 KB")),
        "{report:?}"
    );
}

#[test]
fn nothing_is_saved_when_the_pages_are_small_enough_already() {
    let dir = TempDir::new().unwrap();

    let error = run(&dir, &mut two_photos(), Goal::PerPage(100_000 * KB)).unwrap_err();

    assert!(matches!(error, PdfError::WithinLimit { .. }), "{error}");
    assert!(!dir.path().join("small.pdf").exists());
}

#[test]
fn finding_the_quality_for_a_size_can_be_stopped() {
    let dir = TempDir::new().unwrap();
    let input = two_photos().save(dir.path(), "original.pdf");
    let output = dir.path().join("small.pdf");
    let progress = Progress::default();

    let result = std::thread::scope(|scope| {
        let job =
            scope.spawn(|| compress(&input, Goal::PerPage(50 * KB), &output, IfTaken::Refuse, &progress));
        while !job.is_finished() && progress.counts().is_none_or(|(done, _)| done == 0) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        progress.cancel();
        job.join().unwrap()
    });

    assert!(matches!(result, Err(PdfError::Cancelled)), "{result:?}");
    assert_eq!(progress.counts().unwrap().1, 12, "two pictures, tried five times and then made");
    assert!(!output.exists());
}

#[test]
fn nothing_is_saved_when_a_limit_is_out_of_reach_and_nothing_can_go() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["Words"]);
    pdf.doc.compress();
    let input = dir.path().join("tight.pdf");
    pdf.doc.save_modern(&mut fs::File::create(&input).unwrap()).unwrap();
    let output = dir.path().join("small.pdf");

    let error =
        compress(&input, Goal::PerPage(100), &output, IfTaken::Refuse, &Progress::default()).unwrap_err();

    assert!(matches!(error, PdfError::AlreadySmall { .. }), "{error}");
    assert!(!output.exists());
}

#[test]
fn a_signed_page_does_not_count_the_whole_document() {
    let dir = TempDir::new().unwrap();
    let mut pdf = two_photos();
    // A signature can refer to the document it is for.
    let root = pdf.doc.trailer.get(b"Root").unwrap().clone();
    let reference = dictionary! { "Type" => "SigRef", "Data" => root };
    let signature =
        pdf.doc.add_object(dictionary! { "Type" => "Sig", "Reference" => vec![reference.into()] });
    let field = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "V" => signature };
    let field = pdf.doc.add_object(field);
    pdf.page_mut(0).set("Annots", vec![field.into()]);
    let attached = pdf.doc.add_object(Stream::new(Dictionary::new(), jpeg_photo().content));
    pdf.catalog_mut().set("Attached", attached);

    let (_, report) = run(&dir, &mut pdf, Goal::PerPage(60 * KB)).unwrap();

    let largest = report.largest_page.unwrap();
    assert!(largest <= 60 * KB && largest > 30 * KB, "{report:?}");
    assert!(!report.warnings.iter().any(|warning| warning.contains("still take")), "{report:?}");
}
