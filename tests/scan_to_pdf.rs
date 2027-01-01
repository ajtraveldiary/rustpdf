//! Scanning, and combining scans with pages of PDFs. The scanner is a pretend one.

mod common;
#[path = "common/github.rs"]
mod github;
#[path = "common/window.rs"]
mod window;

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{TestPdf, dict_at, page_dict, page_text, resolve};
use eframe::egui::accesskit::Role;
use eframe::egui::{ViewportCommand, ViewportEvent, ViewportId, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use github::GitHub;
use image::{GrayImage, ImageFormat, Luma, Rgb, RgbImage};
use lopdf::{Dictionary, Document, Object, Stream};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;
use toolkit::pdf::{Assembled, IfTaken, PageChoice, Part, PdfError, Progress, Turn, assemble};
use toolkit::recent::RecentFiles;
use toolkit::scanner::{
    Abilities, ColorMode, Deliver, PaperSource, Picture, ScanError, ScannedPage, Scanner, Scanners, Settings,
    Tray, Whites, save_page,
};
use toolkit::tools::scan_to_pdf::ScanToPdfTool;
use window::{buttons, click, drop_on, has_button, open_app_to_scan, wait_until};

type App = Harness<'static, ToolkitApp>;

const RED: Rgb<u8> = Rgb([200, 20, 20]);
/// A4 at 100 dots per inch.
const A4: (u32, u32) = (827, 1169);

fn bmp(page: impl Into<image::DynamicImage>) -> Vec<u8> {
    let mut data = Cursor::new(Vec::new());
    page.into().write_to(&mut data, ImageFormat::Bmp).unwrap();
    data.into_inner()
}

fn scanned(dir: &TempDir, number: usize, color: ColorMode) -> ScannedPage {
    let picture = Picture { bmp: bmp(RgbImage::from_pixel(A4.0, A4.1, RED)), dots_per_inch: 100 };
    save_page(&picture, color, None, dir.path(), number).unwrap()
}

fn scan(page: ScannedPage) -> Part {
    Part::Scan { page, turn: Turn::default() }
}

fn page(file: usize, page: usize) -> Part {
    Part::Page { file, choice: PageChoice { page, turn: Turn::default() } }
}

fn make(dir: &TempDir, files: &[PathBuf], parts: &[Part]) -> Result<(Document, Assembled), PdfError> {
    let output = dir.path().join("made.pdf");
    let made = assemble(files, parts, &output, IfTaken::Refuse, &Progress::default())?;
    Ok((Document::load(output).unwrap(), made))
}

/// The picture on a page that was scanned.
fn picture(doc: &Document, page: u32) -> Option<&Stream> {
    let resources = page_dict(doc, page).get(b"Resources").ok()?;
    let pictures = resolve(doc, resources).as_dict().ok()?.get(b"XObject").ok()?;
    resolve(doc, resolve(doc, pictures).as_dict().ok()?.get(b"Picture").ok()?).as_stream().ok()
}

/// The text of each page, or "scan" for one that was scanned.
fn contents(path: &Path) -> Vec<String> {
    let doc = Document::load(path).unwrap();
    let content = |page| {
        if picture(&doc, page).is_some() { "scan".to_string() } else { page_text(&doc, page) }
    };
    (1..=doc.get_pages().len() as u32).map(content).collect()
}

// What ends up in the file.

#[test]
fn scans_and_pages_of_several_pdfs_go_in_the_order_given() {
    let dir = TempDir::new().unwrap();
    let files = [
        TestPdf::with_pages(&["A1", "A2", "A3"]).save(dir.path(), "a.pdf"),
        TestPdf::with_pages(&["B1", "B2"]).save(dir.path(), "b.pdf"),
    ];
    let parts = [
        page(0, 2),
        scan(scanned(&dir, 1, ColorMode::Color)),
        Part::Whole { file: 1 },
        page(0, 0),
        scan(scanned(&dir, 2, ColorMode::Gray)),
    ];

    let (_, made) = make(&dir, &files, &parts).unwrap();

    assert_eq!(contents(&dir.path().join("made.pdf")), ["A3", "scan", "B1", "B2", "A1", "scan"]);
    assert_eq!(made.page_count, 6);
    assert_eq!(made.warnings, Vec::<String>::new());
}

#[test]
fn a_scan_is_as_large_as_the_paper_and_can_be_turned() {
    let dir = TempDir::new().unwrap();
    let turned = Part::Scan { page: scanned(&dir, 1, ColorMode::Color), turn: Turn::default().right() };

    let (doc, _) = make(&dir, &[], &[turned]).unwrap();

    let page = page_dict(&doc, 1);
    let size: Vec<f32> = page
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|side| side.as_float().unwrap())
        .collect();
    assert!((size[2] - 595.4).abs() < 0.1 && (size[3] - 841.7).abs() < 0.1, "{size:?}");
    assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    assert!(!doc.catalog().unwrap().has(b"Outlines"), "there is nothing to bookmark");
}

#[test]
fn every_colour_mode_is_stored_in_its_own_way() {
    let dir = TempDir::new().unwrap();
    let modes = [ColorMode::Color, ColorMode::Gray, ColorMode::BlackAndWhite];
    let parts: Vec<Part> =
        modes.into_iter().zip(1..).map(|(mode, number)| scan(scanned(&dir, number, mode))).collect();

    let (doc, _) = make(&dir, &[], &parts).unwrap();

    for (page, colors, bits, filter) in [
        (1, "DeviceRGB", 8, "DCTDecode"),
        (2, "DeviceGray", 8, "DCTDecode"),
        (3, "DeviceGray", 1, "FlateDecode"),
    ] {
        let dict = &picture(&doc, page).unwrap().dict;
        assert_eq!(dict.get(b"ColorSpace").unwrap().as_name().unwrap(), colors.as_bytes(), "page {page}");
        assert_eq!(dict.get(b"BitsPerComponent").unwrap().as_i64().unwrap(), bits, "page {page}");
        assert_eq!(dict.get(b"Filter").unwrap().as_name().unwrap(), filter.as_bytes(), "page {page}");
    }
}

#[test]
fn a_black_and_white_scan_looks_the_same_in_the_pdf() {
    let dir = TempDir::new().unwrap();
    // Not a whole number of bytes wide, with a dark upper left corner.
    let sheet = GrayImage::from_fn(101, 99, |x, y| Luma([if x < 50 && y < 50 { 10 } else { 240 }]));
    let sheet = Picture { bmp: bmp(sheet), dots_per_inch: 100 };
    let sheet = save_page(&sheet, ColorMode::BlackAndWhite, None, dir.path(), 1).unwrap();

    let (doc, _) = make(&dir, &[], &[scan(sheet)]).unwrap();

    let pixels = picture(&doc, 1).unwrap().decompressed_content().unwrap();
    let row = 101usize.div_ceil(8);
    assert_eq!(pixels.len(), row * 99);
    let is_white = |x: usize, y: usize| pixels[y * row + x / 8] >> (7 - x % 8) & 1 == 1;
    assert_eq!(
        [is_white(0, 0), is_white(49, 49), is_white(50, 0), is_white(100, 98)],
        [false, false, true, true]
    );
}

#[test]
fn nothing_of_the_pages_that_were_left_out_stays() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&["Keep", "Private"]);
    let secret = pdf.doc.add_object(Stream::new(Dictionary::new(), b"SECRET".to_vec()));
    pdf.page_mut(1).set("Notes", secret);
    let file = pdf.save(dir.path(), "report.pdf");

    let (doc, _) = make(&dir, &[file], &[page(0, 0), scan(scanned(&dir, 1, ColorMode::Gray))]).unwrap();

    let streams = doc.objects.values().filter_map(|object| Object::as_stream(object).ok());
    for stream in streams {
        let content = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
        for word in [&b"SECRET"[..], b"Private"] {
            assert!(!content.windows(word.len()).any(|part| part == word));
        }
    }
    let bookmarks = dict_at(&doc, doc.catalog().unwrap(), "Outlines");
    assert_eq!(bookmarks.get(b"Count").unwrap().as_i64().unwrap(), 1, "one for the PDF");
}

#[test]
fn an_original_is_never_replaced() {
    let dir = TempDir::new().unwrap();
    let file = TestPdf::with_pages(&["One"]).save(dir.path(), "report.pdf");

    let result = assemble(
        std::slice::from_ref(&file),
        &[Part::Whole { file: 0 }],
        &file,
        IfTaken::Replace,
        &Progress::default(),
    );

    assert!(matches!(result, Err(PdfError::OutputIsInput { .. })), "{result:?}");
}

// What the user sees and does.

/// A scanner with a glass and a feeder. It gives a number of pages, and then maybe a problem.
#[derive(Default)]
struct Pretend {
    pages: usize,
    /// The colour of its pages, or else red.
    paper: Mutex<Option<Rgb<u8>>>,
    problem: Mutex<Option<ScanError>>,
    is_missing: AtomicBool,
    /// Goes on until it is stopped.
    is_endless: bool,
    /// What it still sends after that.
    pages_after_stop: usize,
    used: Mutex<Vec<Settings>>,
    was_stopped: AtomicBool,
}

impl Scanners for Pretend {
    fn list(&self) -> Result<Vec<Scanner>, ScanError> {
        let scanner = Scanner { id: "1".into(), name: "Pretend 100".into() };
        // It is there the next time.
        Ok(if self.is_missing.swap(false, Relaxed) { vec![] } else { vec![scanner] })
    }

    fn abilities(&self, _: &Scanner) -> Result<Abilities, ScanError> {
        let tray = |source, colors: &[ColorMode]| Tray {
            source,
            colors: colors.to_vec(),
            resolutions: vec![100, 200, 300],
            largest: (8500, 11700),
        };
        let trays = vec![
            tray(PaperSource::Glass, &[ColorMode::Color, ColorMode::Gray, ColorMode::BlackAndWhite]),
            tray(PaperSource::Feeder, &[ColorMode::Gray]),
        ];
        Ok(Abilities { trays })
    }

    fn scan(
        &self,
        _: &Scanner,
        settings: Settings,
        stop: &Arc<AtomicBool>,
        mut deliver: Deliver,
    ) -> Result<(), ScanError> {
        self.used.lock().unwrap().push(settings);
        let paper = self.paper.lock().unwrap().unwrap_or(RED);
        for _ in 0..self.pages {
            deliver(Picture { bmp: bmp(RgbImage::from_pixel(A4.0, A4.1, paper)), dots_per_inch: 100 })?;
        }
        while self.is_endless && !stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..self.pages_after_stop {
            // Long enough for the window to have noticed that the user wants to stop.
            std::thread::sleep(Duration::from_millis(100));
            deliver(Picture { bmp: bmp(RgbImage::from_pixel(A4.0, A4.1, RED)), dots_per_inch: 100 })?;
        }
        self.was_stopped.store(stop.load(Relaxed), Relaxed);
        self.problem.lock().unwrap().take().map_or(Ok(()), Err)
    }
}

/// Opens the tool, with files going to `dir`.
fn open(scanner: &Arc<Pretend>, dir: &TempDir) -> App {
    let whites = Whites::load(dir.path().join("white.tsv"));
    let mut app = open_app_to_scan(ScanToPdfTool::new(scanner.clone(), dir.path(), whites));
    click(&mut app, "Scan to PDF: Scan, add PDFs, combine");
    app
}

fn open_ready(scanner: &Arc<Pretend>, dir: &TempDir) -> App {
    let mut app = open(scanner, dir);
    wait_until(&mut app, |app| has_button(app, "Start scanning"));
    app
}

fn choose(app: &mut App, list: &str, choice: &str) {
    app.get_by_role_and_label(Role::ComboBox, list).click();
    app.run_steps(4);
    click(app, choice);
}

fn save(app: &mut App, button: &str) {
    click(app, button);
    wait_until(app, |app| has_button(app, "Show in folder"));
}

#[test]
fn scanned_pages_can_be_left_out_and_saved() {
    let dir = TempDir::new().unwrap();
    let scanner = Arc::new(Pretend { pages: 3, ..Pretend::default() });
    let mut app = open_ready(&scanner, &dir);

    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "3. Scan 3") && has_button(app, "Export 3 pages"));
    click(&mut app, "2. Scan 2");
    click(&mut app, "Turn Scan 1 right");
    save(&mut app, "Export 2 pages");

    let path = dir.path().join("scan.pdf");
    assert_eq!(contents(&path), ["scan", "scan"]);
    let doc = Document::load(path).unwrap();
    assert_eq!(page_dict(&doc, 1).get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    assert!(!page_dict(&doc, 2).has(b"Rotate"));
}

#[test]
fn a_pdf_stays_a_stack_until_it_is_clicked() {
    let dir = TempDir::new().unwrap();
    let scanner = Arc::new(Pretend { pages: 1, ..Pretend::default() });
    let mut app = open_ready(&scanner, &dir);
    let report = TestPdf::with_pages(&["One", "Two", "Three"]).save(dir.path(), "report.pdf");

    drop_on(&mut app, &[report]);
    wait_until(&mut app, |app| has_button(app, "1. report.pdf, 3 pages"));
    click(&mut app, "Scan");
    wait_until(&mut app, |app| has_button(app, "2. Scan 1") && has_button(app, "Export 4 pages"));
    click(&mut app, "1. report.pdf, 3 pages");
    assert!(has_button(&app, "3. Page 3, report.pdf") && has_button(&app, "4. Scan 1"));

    click(&mut app, "Remove page 1 of report.pdf");
    app.get_by_role_and_label(Role::Button, "3. Scan 1").focus();
    app.run_steps(2);
    app.key_press_modifiers(eframe::egui::Modifiers::ALT, eframe::egui::Key::ArrowLeft);
    app.run_steps(4);
    save(&mut app, "Export 3 pages");

    assert_eq!(contents(&dir.path().join("scan.pdf")), ["Two", "scan", "Three"]);
}

#[test]
fn a_whole_stack_can_be_left_out() {
    let dir = TempDir::new().unwrap();
    let mut app = open_ready(&Arc::default(), &dir);
    let paths = ["a.pdf", "b.pdf"].map(|name| TestPdf::with_pages(&[name, name]).save(dir.path(), name));

    drop_on(&mut app, &paths);
    wait_until(&mut app, |app| has_button(app, "Export 4 pages"));
    app.get_by_role_and_label(Role::CheckBox, "Include a.pdf").click();
    app.run_steps(4);
    assert!(has_button(&app, "1. a.pdf, 2 pages"), "it is still a stack");
    save(&mut app, "Export 2 pages");

    assert_eq!(contents(&dir.path().join("scan.pdf")), ["b.pdf", "b.pdf"]);
}

#[test]
fn the_scanner_gets_the_settings_that_were_chosen() {
    let dir = TempDir::new().unwrap();
    let scanner = Arc::new(Pretend { pages: 1, ..Pretend::default() });
    let mut app = open_ready(&scanner, &dir);

    choose(&mut app, "Resolution", "200 dpi");
    choose(&mut app, "Colour", "Black & white");
    click(&mut app, "Scan");
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));
    // The feeder of this scanner only knows grey.
    choose(&mut app, "Paper from", "Feeder");
    click(&mut app, "Scan");
    wait_until(&mut app, |app| has_button(app, "Export 2 pages"));

    let used = scanner.used.lock().unwrap();
    let used: Vec<_> = used.iter().map(|used| (used.source, used.color, used.dots_per_inch)).collect();
    let expected =
        [(PaperSource::Glass, ColorMode::BlackAndWhite, 200), (PaperSource::Feeder, ColorMode::Gray, 200)];
    assert_eq!(used, expected);
}

/// The middle of the first page in the PDF that was saved.
fn middle_of_first_page(dir: &TempDir) -> [u8; 3] {
    let doc = Document::load(dir.path().join("scan.pdf")).unwrap();
    let page = image::load_from_memory(&picture(&doc, 1).unwrap().content).unwrap().into_rgb8();
    page.get_pixel(page.width() / 2, page.height() / 2).0
}

#[test]
fn a_blank_sheet_teaches_the_app_what_white_is() {
    let dir = TempDir::new().unwrap();
    let paper = Mutex::new(Some(Rgb([231, 226, 239])));
    let scanner = Arc::new(Pretend { pages: 1, paper, ..Pretend::default() });
    let mut app = open_ready(&scanner, &dir);

    click(&mut app, "Calibrate");
    assert!(app.query_by_label("Put a blank white sheet on the glass.").is_some());
    click(&mut app, "Scan the sheet");
    wait_until(&mut app, |app| app.query_by_label("White is calibrated").is_some());
    assert!(!has_button(&app, "1. Scan 1"), "the blank sheet is not a page");
    drop(app);

    // It is still known the next time.
    let mut app = open_ready(&scanner, &dir);
    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));
    save(&mut app, "Export 1 page");
    assert_eq!(middle_of_first_page(&dir), [255; 3]);

    click(&mut app, "Reset");
    assert!(has_button(&app, "Calibrate"));
}

#[test]
fn a_sheet_that_is_not_white_teaches_nothing() {
    let dir = TempDir::new().unwrap();
    let mut app = open_ready(&Arc::new(Pretend { pages: 1, ..Pretend::default() }), &dir);

    click(&mut app, "Calibrate");
    click(&mut app, "Scan the sheet");
    wait_until(&mut app, |app| app.query_by_label_contains("not blank and white").is_some());

    assert!(has_button(&app, "Scan the sheet"), "it can be tried again");
    click(&mut app, "Cancel");
    assert!(has_button(&app, "Calibrate") && has_button(&app, "Start scanning"));
}

#[test]
fn calibrating_can_be_cancelled_halfway() {
    let dir = TempDir::new().unwrap();
    let scanner = Arc::new(Pretend { is_endless: true, pages_after_stop: 2, ..Pretend::default() });
    let mut app = open_ready(&scanner, &dir);

    click(&mut app, "Calibrate");
    click(&mut app, "Scan the sheet");
    click(&mut app, "Cancel");

    assert!(app.query_by_label("Stopping…").is_some());
    assert!(!has_button(&app, "Start scanning"), "the scanner is still busy");
    wait_until(&mut app, |app| has_button(app, "Calibrate"));
    assert!(scanner.was_stopped.load(Relaxed));
    assert!(has_button(&app, "Start scanning"));
}

#[test]
fn pages_scanned_before_a_paper_jam_are_kept() {
    let dir = TempDir::new().unwrap();
    let problem = Mutex::new(Some(ScanError::PaperJam));
    let mut app = open_ready(&Arc::new(Pretend { pages: 2, problem, ..Pretend::default() }), &dir);

    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| app.query_by_label_contains("Paper is stuck").is_some());

    assert!(has_button(&app, "Export 2 pages"), "{:?}", buttons(&app));
}

#[test]
fn a_scan_can_be_stopped_and_no_page_is_lost() {
    let dir = TempDir::new().unwrap();
    let scanner = Arc::new(Pretend { pages: 1, is_endless: true, pages_after_stop: 2, ..Pretend::default() });
    let mut app = open_ready(&scanner, &dir);

    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "1. Scan 1"));
    assert!(app.query_by_label_contains("once the scan is finished").is_some());
    click(&mut app, "Stop scanning");

    assert!(app.query_by_label("Stopping…").is_some());
    wait_until(&mut app, |app| app.query_by_label_contains("once the scan is finished").is_none());
    assert!(scanner.was_stopped.load(Relaxed));
    assert!(has_button(&app, "Export 3 pages"), "{:?}", buttons(&app));
    assert!(has_button(&app, "Scan"), "it can scan again");
}

#[test]
fn a_pdf_that_was_left_out_is_not_replaced_either() {
    let dir = TempDir::new().unwrap();
    let mut app = open_ready(&Arc::new(Pretend { pages: 1, ..Pretend::default() }), &dir);
    // It has the name that the new PDF would get.
    let original = TestPdf::with_pages(&["One", "Two"]).save(dir.path(), "scan.pdf");
    let before = std::fs::read(&original).unwrap();
    drop_on(&mut app, std::slice::from_ref(&original));
    wait_until(&mut app, |app| has_button(app, "Export 2 pages"));
    click(&mut app, "Scan");
    wait_until(&mut app, |app| has_button(app, "Export 3 pages"));

    app.get_by_role_and_label(Role::CheckBox, "Include scan.pdf").click();
    app.run_steps(4);
    click(&mut app, "Export 1 page");
    click(&mut app, "Replace");
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));

    assert_eq!(std::fs::read(&original).unwrap(), before);
}

/// Closes the window the way its × does. Returns whether the app kept it open.
fn close(app: &mut App) -> bool {
    let root = app.input_mut().viewports.entry(ViewportId::ROOT).or_default();
    root.events.push(ViewportEvent::Close);
    app.step();
    let commands = &app.output().viewport_output[&ViewportId::ROOT].commands;
    let kept_open = commands.contains(&ViewportCommand::CancelClose);
    app.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.clear();
    app.run_steps(4);
    kept_open
}

#[test]
fn closing_asks_first_while_scans_are_not_saved() {
    let dir = TempDir::new().unwrap();
    let mut app = open_ready(&Arc::new(Pretend { pages: 1, ..Pretend::default() }), &dir);
    assert!(!close(&mut app), "there is nothing to lose yet");

    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));
    assert!(close(&mut app));
    click(&mut app, "Keep open");
    assert!(!has_button(&app, "Close anyway"));
    assert!(close(&mut app), "it asks every time");
    click(&mut app, "Keep open");

    save(&mut app, "Export 1 page");
    assert!(!close(&mut app), "the scan is saved");
}

#[test]
fn an_update_does_not_throw_scans_away() {
    let (dir, program) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let github = GitHub::with_release("2.0.0");
    let scanner = Arc::new(Pretend { pages: 1, ..Pretend::default() });
    let tool = ScanToPdfTool::new(scanner, dir.path(), Whites::load(dir.path().join("white.tsv")));
    let updates = github.updates(program.path());
    let mut app = Harness::builder().with_size(vec2(1280.0, 800.0)).build_eframe(|cc| {
        ToolkitApp::with_scan_tool(&cc.egui_ctx, RecentFiles::default(), tool).with_updates(updates)
    });
    click(&mut app, "Scan to PDF: Scan, add PDFs, combine");
    wait_until(&mut app, |app| has_button(app, "Start scanning"));
    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));

    click(&mut app, "Check for updates");
    wait_until(&mut app, |app| has_button(app, "Update"));
    click(&mut app, "Update");
    wait_until(&mut app, |_| program.path().join("toolkit.old.exe").exists());
    // What Windows does once the app asks it to close the window.
    assert!(close(&mut app));
    click(&mut app, "Keep open");

    assert!(has_button(&app, "Export 1 page"));
    assert!(has_button(&app, "Restart to update"), "the new version is already in place");
}

#[test]
fn a_scanner_that_was_off_can_be_looked_for_again() {
    let dir = TempDir::new().unwrap();
    let scanner = Arc::new(Pretend { is_missing: true.into(), ..Pretend::default() });
    let mut app = open(&scanner, &dir);
    wait_until(&mut app, |app| app.query_by_label("No scanner found").is_some());
    assert!(has_button(&app, "Add PDFs"), "PDFs can be combined without one");

    click(&mut app, "Look again");

    wait_until(&mut app, |app| has_button(app, "Start scanning"));
}

#[test]
fn undo_does_not_take_back_a_scan() {
    let dir = TempDir::new().unwrap();
    let mut app = open_ready(&Arc::new(Pretend { pages: 2, ..Pretend::default() }), &dir);
    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "Export 2 pages"));

    click(&mut app, "Remove everything");
    assert!(!has_button(&app, "1. Scan 1"));
    click(&mut app, "Undo (Ctrl+Z)");

    assert!(has_button(&app, "1. Scan 1") && has_button(&app, "2. Scan 2"));
}

#[test]
fn all_pages_on_the_desk_can_be_looked_at_up_close() {
    let dir = TempDir::new().unwrap();
    let mut app = open_ready(&Arc::new(Pretend { pages: 1, ..Pretend::default() }), &dir);
    click(&mut app, "Start scanning");
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));
    drop_on(&mut app, &[TestPdf::with_pages(&["One", "Two"]).save(dir.path(), "report.pdf")]);
    wait_until(&mut app, |app| has_button(app, "Export 3 pages"));

    click(&mut app, "Look at Scan 1");
    assert!(app.query_by_label("Page 1 of 3").is_some());
    click(&mut app, "Next page");
    assert!(app.query_by_label("report.pdf").is_some());
    click(&mut app, "Back");

    assert!(has_button(&app, "Export 3 pages"));
}
