//! Make scans searchable. A stand-in reads the pages, except in the two tests that need Tesseract.

mod common;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use common::{TestPdf, page_text};
use image::{GenericImageView, RgbImage};
use lopdf::{Dictionary, Document, Object, Stream};
use tempfile::TempDir;
use toolkit::pdf::{IfTaken, PdfError, Progress};
use toolkit::tools::ocr_pdf::{Engine, Language, PageText, Reader, TextReport, make_searchable};
use toolkit::tools::pdf_to_images::{Export, Format, export_pages};

/// What the stand-in says a page has.
const PLAIN: &str = "First line\nSecond line";
const BLACK_SQUARE: &str = "0 g 130 260 60 40 re f";

/// A page of the size of `picture` that draws `content` and knows the font `F1`.
fn sheet(picture: &RgbImage, dots_per_inch: u32, content: &str) -> PageText {
    let mut pdf = TestPdf::with_pages(&[""]);
    let content = pdf.doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let side = |pixels: u32| Object::from(pixels as f32 * 72.0 / dots_per_inch as f32);
    let page = pdf.page_mut(0);
    page.set("Contents", content);
    page.set("MediaBox", vec![0.into(), 0.into(), side(picture.width()), side(picture.height())]);
    PageText { layer: pdf.doc, plain: format!("{PLAIN}\n\u{c}") }
}

/// Stands in for Tesseract: every page says the same, invisibly.
fn hello(picture: &RgbImage, dots_per_inch: u32) -> Result<PageText, PdfError> {
    Ok(sheet(picture, dots_per_inch, "BT 3 Tr /F1 12 Tf 20 20 Td (Hello scan) Tj ET"))
}

/// Paints a red square exactly over the black one, wherever that is in the picture.
fn cover(picture: &RgbImage, dots_per_inch: u32) -> Result<PageText, PdfError> {
    let dark = picture.enumerate_pixels().filter(|(_, _, pixel)| pixel.0[0] < 128);
    let (left, top, right, bottom) = dark.fold((u32::MAX, u32::MAX, 0, 0), |(l, t, r, b), (x, y, _)| {
        (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1))
    });
    let points = |pixels: u32| pixels as f32 * 72.0 / dots_per_inch as f32;
    let (x, y) = (points(left), points(picture.height() - bottom));
    let content = format!("1 0 0 rg {x} {y} {} {} re f", points(right - left), points(bottom - top));
    Ok(sheet(picture, dots_per_inch, &content))
}

fn scan(contents: &[&str]) -> TestPdf {
    let mut pdf = TestPdf::with_pages(&vec![""; contents.len()]);
    for (page, content) in contents.iter().enumerate() {
        let content = pdf.doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
        pdf.page_mut(page).set("Contents", content);
    }
    pdf
}

fn run(dir: &TempDir, pdf: &mut TestPdf, reader: Reader) -> Result<TextReport, PdfError> {
    let input = pdf.save(dir.path(), "scan.pdf");
    make_searchable(&input, reader, &dir.path().join("new.pdf"), IfTaken::Refuse, &Progress::default())
}

fn seen(pdf: &Path, picture: &Path) -> image::DynamicImage {
    let export = Export { pages: vec![0], format: Format::Png, dots_per_inch: 72.0 };
    export_pages(pdf, &export, picture, IfTaken::Replace, &Progress::default()).unwrap();
    image::open(picture).unwrap()
}

#[test]
fn the_text_lies_exactly_over_the_scan_however_the_page_is_turned() {
    for rotation in [0, 90, 180, 270] {
        let dir = TempDir::new().unwrap();
        // The leftover "cm" and "q" of a careless program must not move the text either.
        let mut pdf = scan(&[&format!("{BLACK_SQUARE} q 3 0 0 3 0 0 cm")]);
        let page = pdf.page_mut(0);
        page.set("Rotate", rotation);
        page.set("CropBox", vec![100.into(), 200.into(), 300.into(), 500.into()]);

        // The text goes under the scan, so the black square has to go for the red one to be seen.
        run(&dir, &mut pdf, &cover).unwrap();
        let mut doc = Document::load(dir.path().join("new.pdf")).unwrap();
        let page = doc.page_iter().next().unwrap();
        let contents =
            doc.get_dictionary(page).unwrap().get(b"Contents").unwrap().as_array().unwrap().clone();
        doc.get_dictionary_mut(page).unwrap().set("Contents", vec![contents[0].clone()]);
        doc.save(dir.path().join("red.pdf")).unwrap();

        let before = seen(&dir.path().join("scan.pdf"), &dir.path().join("before.png"));
        let after = seen(&dir.path().join("red.pdf"), &dir.path().join("after.png"));
        assert_eq!(before.dimensions(), after.dimensions());
        let (before, after) = (before.into_rgb8(), after.into_rgb8());
        let wrong = before
            .pixels()
            .zip(after.pixels())
            .filter(|(before, after)| (before.0[0] < 128) != (after.0[1] < 128));
        let wrong = wrong.count();
        assert!(before.pixels().any(|pixel| pixel.0[0] < 128));
        assert!(wrong <= 100, "turned by {rotation}: {wrong} pixels differ, more than the edge");
    }
}

#[test]
fn scans_get_text_and_look_the_same() {
    let dir = TempDir::new().unwrap();
    let mut pdf = scan(&[BLACK_SQUARE, BLACK_SQUARE]);

    let report = run(&dir, &mut pdf, &hello).unwrap();

    assert_eq!((report.read, report.skipped), (2, 0));
    let new = Document::load(dir.path().join("new.pdf")).unwrap();
    let has_text = |page: u32| {
        let page = new.get_pages()[&page];
        let resources = new.get_dictionary(page).unwrap().get(b"Resources").unwrap().as_dict().unwrap();
        let (_, drawing) = resources.get(b"XObject").unwrap().as_dict().unwrap().iter().next().unwrap();
        let drawing = common::resolve(&new, drawing).as_stream().unwrap().get_plain_content().unwrap();
        String::from_utf8(drawing).unwrap().contains("Hello scan")
    };
    assert!(has_text(1) && has_text(2));
    let before = seen(&dir.path().join("scan.pdf"), &dir.path().join("before.png"));
    let after = seen(&dir.path().join("new.pdf"), &dir.path().join("after.png"));
    assert!(before == after, "the text can't be seen");
}

#[test]
fn pages_with_text_are_left_alone() {
    let dir = TempDir::new().unwrap();
    let words = "Enough words to be sure that somebody typed this page on a keyboard.";
    let mut pdf = TestPdf::with_pages(&[words, "Scanned by an app"]);
    let read = AtomicUsize::new(0);
    let counting = |picture: &RgbImage, dots_per_inch| {
        read.fetch_add(1, Relaxed);
        hello(picture, dots_per_inch)
    };

    let report = run(&dir, &mut pdf, &counting).unwrap();

    assert_eq!((report.read, report.skipped, read.load(Relaxed)), (1, 1, 1));
    let new = Document::load(dir.path().join("new.pdf")).unwrap();
    assert_eq!(page_text(&new, 1), words);
}

#[test]
fn nothing_is_saved_when_all_text_can_be_searched_already() {
    let dir = TempDir::new().unwrap();
    let mut scanned = scan(&[BLACK_SQUARE]);
    let long = |picture: &RgbImage, dots_per_inch| {
        let words =
            "BT 3 Tr /F1 12 Tf (A page full of words that were read from a scan some time ago.) Tj ET";
        Ok(sheet(picture, dots_per_inch, words))
    };
    run(&dir, &mut scanned, &long).unwrap();
    let output = dir.path().join("again.pdf");
    let input = dir.path().join("new.pdf");

    let error = make_searchable(&input, &long, &output, IfTaken::Refuse, &Progress::default()).unwrap_err();

    assert!(error.to_string().contains("can already be searched"), "{error}");
    assert!(!output.exists());
}

#[test]
fn a_page_that_can_not_be_read_stops_everything() {
    let dir = TempDir::new().unwrap();
    let fail = |_: &RgbImage, _| Err(PdfError::TextRecognition("out of ink".to_string()));

    let error = run(&dir, &mut scan(&[BLACK_SQUARE]), &fail).unwrap_err();

    assert_eq!(error.to_string(), "out of ink");
    assert!(!dir.path().join("new.pdf").exists());
}

/// Reads a real page. Without Tesseract on this computer there is nothing to test.
#[test]
fn tesseract_reads_a_page() {
    let Some(engine) = Engine::find().filter(|engine| engine.knows(Language::English)) else {
        eprintln!("skipped: Tesseract is not installed");
        return;
    };
    let dir = TempDir::new().unwrap();
    // Text becomes a picture first, as on a scan.
    let typed = TestPdf::with_pages(&["Invoice for seven chairs"]).save(dir.path(), "typed.pdf");
    let photo = dir.path().join("photo.png");
    let export = Export { pages: vec![0], format: Format::Png, dots_per_inch: 300.0 };
    export_pages(&typed, &export, &photo, IfTaken::Refuse, &Progress::default()).unwrap();
    let scan = dir.path().join("scan.pdf");
    let size = toolkit::tools::images_to_pdf::PageSize::A4;
    toolkit::tools::images_to_pdf::join_pictures(
        &[photo],
        size,
        &scan,
        IfTaken::Refuse,
        &Progress::default(),
    )
    .unwrap();
    let languages: Vec<Language> = [Language::English, Language::Malayalam]
        .into_iter()
        .filter(|language| engine.knows(*language))
        .collect();
    let progress = Progress::default();
    let reader = |picture: &RgbImage, dots| engine.read(picture, dots, &languages, &progress);
    let output = dir.path().join("searchable.pdf");

    make_searchable(&scan, &reader, &output, IfTaken::Refuse, &progress).unwrap();

    assert!(fs::metadata(&output).unwrap().len() > 0);
    // Tesseract writes each letter as two bytes, which are its Unicode number.
    let doc = Document::load(&output).unwrap();
    let forms = doc.objects.values().filter_map(|object| object.as_stream().ok());
    let text: String = forms
        .filter_map(|form| form.get_plain_content().ok())
        .map(|c| String::from_utf8_lossy(&c).into_owned())
        .collect();
    let word: String = "Invoice".encode_utf16().map(|letter| format!("{letter:04X}")).collect();
    assert!(text.to_uppercase().contains(&word), "{text}");
}

#[test]
fn drawings_nested_without_end_do_no_harm() {
    let dir = TempDir::new().unwrap();
    let mut pdf = scan(&["/F Do"]);
    let mut inner = pdf.doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
    for _ in 0..60_000 {
        let mut dict = Dictionary::new();
        dict.set("Subtype", "Form");
        let drawings = Dictionary::from_iter([("F", Object::from(inner))]);
        dict.set("Resources", Dictionary::from_iter([("XObject", Object::from(drawings))]));
        inner = pdf.doc.add_object(Stream::new(dict, b"/F Do".to_vec()));
    }
    let drawings = Dictionary::from_iter([("F", Object::from(inner))]);
    pdf.page_mut(0).set("Resources", Dictionary::from_iter([("XObject", Object::from(drawings))]));
    let fail = |_: &RgbImage, _| Err(PdfError::TextRecognition("not needed".to_string()));

    // Whether it can be drawn is not the point here, only that the app survives.
    assert!(run(&dir, &mut pdf, &fail).is_err());
}

/// Old text spells some Malayalam letters in another way, which looks the same but is not found.
#[test]
fn malayalam_is_found_the_way_it_is_typed_today() {
    let is_ready = |engine: &Engine| engine.knows(Language::English) && engine.knows(Language::Malayalam);
    let Some(engine) = Engine::find().filter(is_ready) else {
        eprintln!("skipped: Tesseract with Malayalam is not installed");
        return;
    };
    let picture = image::load_from_memory(include_bytes!("common/malayalam.png")).unwrap().into_rgb8();
    let languages = [Language::English, Language::Malayalam];

    let read = engine.read(&picture, 150, &languages, &Progress::default()).unwrap();

    let page = read.layer.page_iter().next().unwrap();
    let content = String::from_utf8(read.layer.get_page_content(page)).unwrap().to_uppercase();
    for word in ["കരാർ", "തമ്മിൽ", "ജൂൺ", "വാടകക്കാരനും"] {
        let letters: String = word.encode_utf16().map(|letter| format!("{letter:04X}")).collect();
        assert!(content.contains(&letters), "{word}: {content}");
        assert!(read.plain.contains(word), "{word}: {}", read.plain);
    }
    assert!(!content.contains("200D"), "{content}");
}

#[test]
fn the_text_comes_page_after_page_for_copying() {
    let dir = TempDir::new().unwrap();
    let typed = "Enough words to be sure that somebody typed this page on a keyboard.";
    let blank = |picture: &RgbImage, dots| Ok(PageText { plain: " \n\u{c}".into(), ..hello(picture, dots)? });

    let report = run(&dir, &mut TestPdf::with_pages(&["", typed, ""]), &hello).unwrap();
    let nothing = make_searchable(
        &TestPdf::with_pages(&["", ""]).save(dir.path(), "blank.pdf"),
        &blank,
        &dir.path().join("blank new.pdf"),
        IfTaken::Refuse,
        &Progress::default(),
    );

    assert_eq!(report.text, format!("{PLAIN}\n\n{PLAIN}"));
    assert_eq!(nothing.unwrap().text, "");
}
