//! Uses each tool from its button on Home to the file it makes.

mod common;
#[path = "common/window.rs"]
mod window;

use std::path::{Path, PathBuf};

use common::{TestPdf, encrypted, page_dict, page_text};
use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use image::{Rgb, RgbImage};
use lopdf::{Dictionary, Document, Object, Stream};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;
use window::{buttons, click, drop_on, has_button, open_app, wait_until};

const PAGES: [&str; 4] = ["One", "Two", "Three", "Four"];

type App = Harness<'static, ToolkitApp>;

/// Opens a tool and drops a file on it.
fn open(tool: &str, path: &Path) -> App {
    let mut app = open_app();
    let card = buttons(&app).into_iter().find(|label| label.starts_with(&format!("{tool}: ")));
    click(&mut app, &card.unwrap_or_else(|| panic!("{tool} is not on Home")));
    drop_on(&mut app, &[path.to_path_buf()]);
    wait_until(&mut app, |app| has_button(app, "Open another"));
    app
}

fn open_report(tool: &str, dir: &TempDir) -> App {
    let mut app = open(tool, &TestPdf::with_pages(&PAGES).save(dir.path(), "report.pdf"));
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));
    app
}

/// A PDF that is packed as tightly as it can be.
fn tight_report(dir: &TempDir) -> PathBuf {
    let path = dir.path().join("tight.pdf");
    let mut pdf = TestPdf::with_pages(&PAGES);
    pdf.doc.compress();
    pdf.doc.save_modern(&mut std::fs::File::create(&path).unwrap()).unwrap();
    path
}

/// Presses the button that saves, and waits for the result.
fn save(app: &mut App, button: &str) {
    click(app, button);
    wait_until(app, |app| has_button(app, "Show in folder") || has_button(app, "Open"));
}

fn choose(app: &mut App, title: &str) {
    app.query_all_by_role(Role::RadioButton)
        .find(|node| format!("{node:?}").contains(title))
        .unwrap_or_else(|| panic!("no choice called {title}"))
        .click();
    app.run_steps(4);
}

fn texts(path: PathBuf) -> Vec<String> {
    let doc = Document::load(path).unwrap();
    (1..=doc.get_pages().len() as u32).map(|page| page_text(&doc, page)).collect()
}

#[test]
fn split_saves_the_pages_that_were_clicked() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Split PDF", &dir);
    assert!(app.query_by_label("Pick at least one page.").is_some());

    click(&mut app, "2. Page 2");
    click(&mut app, "4. Page 4");
    save(&mut app, "Export 2 pages");

    assert_eq!(texts(dir.path().join("report pages.pdf")), ["Two", "Four"]);
}

#[test]
fn split_saves_the_pages_that_were_typed() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Split PDF", &dir);

    let field = app.get_by_role_and_label(Role::TextInput, "Pages, such as 1-3, 7");
    field.focus();
    app.run_steps(2);
    app.get_by_role_and_label(Role::TextInput, "Pages, such as 1-3, 7").type_text("1, 3-4");
    app.run_steps(4);
    save(&mut app, "Export 3 pages");

    assert_eq!(texts(dir.path().join("report pages.pdf")), ["One", "Three", "Four"]);
}

#[test]
fn split_cuts_a_pdf_into_equal_parts() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Split PDF", &dir);

    choose(&mut app, "Equal parts");
    click(&mut app, "More pages");
    save(&mut app, "Export 2 PDFs");

    let folder = dir.path().join("report pages");
    assert_eq!(texts(folder.join("report, pages 1-2.pdf")), ["One", "Two"]);
    assert_eq!(texts(folder.join("report, pages 3-4.pdf")), ["Three", "Four"]);
}

#[test]
fn organize_turns_and_removes_pages() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Organize pages", &dir);
    assert!(app.query_by_label("Nothing has been changed yet.").is_some());

    click(&mut app, "Remove page 1");
    click(&mut app, "Turn Page 3 right");
    save(&mut app, "Export 3 pages");

    let path = dir.path().join("report organized.pdf");
    let doc = Document::load(&path).unwrap();
    assert_eq!(texts(path), ["Two", "Three", "Four"]);
    let rotation = |page| page_dict(&doc, page).get(b"Rotate").and_then(Object::as_i64).ok();
    assert_eq!([rotation(1), rotation(2), rotation(3)], [None, Some(90), None]);
}

#[test]
fn organize_can_take_everything_back() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Organize pages", &dir);
    click(&mut app, "Remove page 2");
    assert!(!has_button(&app, "Export 4 pages"));

    click(&mut app, "Undo (Ctrl+Z)");
    assert!(has_button(&app, "Export 4 pages"));
    click(&mut app, "Remove page 2");
    click(&mut app, "Turn all right");
    click(&mut app, "Start over");

    assert!(has_button(&app, "Export 4 pages"));
    assert!(app.query_by_label("Nothing has been changed yet.").is_some());
}

#[test]
fn unlock_needs_the_right_password() {
    let dir = TempDir::new().unwrap();
    let mut app = open("Remove password", &encrypted("letmein").save(dir.path(), "locked.pdf"));
    wait_until(&mut app, |app| app.query_by_label("Password").is_some());
    let output = dir.path().join("locked unlocked.pdf");
    let type_password = |app: &mut App, text: &str| {
        app.get_by_role(Role::PasswordInput).focus();
        app.run_steps(2);
        app.get_by_role(Role::PasswordInput).type_text(text);
        app.run_steps(4);
    };

    type_password(&mut app, "let");
    click(&mut app, "Export");
    wait_until(&mut app, |app| app.query_by_label_contains("That password does not open").is_some());
    assert!(!output.exists());
    type_password(&mut app, "mein");
    save(&mut app, "Export");

    assert!(!Document::load(output).unwrap().was_encrypted());
}

#[test]
fn images_become_a_pdf_and_a_pdf_becomes_images() {
    let dir = TempDir::new().unwrap();
    let photo = dir.path().join("photo.png");
    RgbImage::from_pixel(60, 40, Rgb([200, 0, 0])).save(&photo).unwrap();
    let mut app = open_app();

    // Dropped on Home, a picture goes to the tool that takes pictures.
    drop_on(&mut app, &[photo]);
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));
    save(&mut app, "Export 1 page");
    let made = dir.path().join("images.pdf");
    let mut app = open("PDF to images", &made);
    wait_until(&mut app, |app| has_button(app, "Export 1 image"));
    choose(&mut app, "JPG");
    save(&mut app, "Export 1 image");

    let picture = image::open(dir.path().join("images pages.jpg")).unwrap().into_rgb8();
    assert!(picture.width() > picture.height(), "A4 on its side, like the photo");
    assert!(picture.get_pixel(picture.width() / 2, picture.height() / 2).0[0] > 180);
}

#[test]
fn compress_says_how_much_smaller_it_is() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&PAGES);
    let filler = pdf.doc.add_object(Stream::new(Dictionary::new(), vec![b' '; 500_000]));
    pdf.catalog_mut().set("Metadata", filler);
    let mut app = open("Compress PDF", &pdf.save(dir.path(), "report.pdf"));
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));

    save(&mut app, "Export");

    assert!(app.query_by_label_contains("% smaller.").is_some());
    assert_eq!(texts(dir.path().join("report compressed.pdf")), PAGES);
}

#[test]
fn compress_can_aim_for_a_size_per_page() {
    let dir = TempDir::new().unwrap();
    let mut pdf = TestPdf::with_pages(&PAGES);
    let filler = pdf.doc.add_object(Stream::new(Dictionary::new(), vec![b' '; 1_000_000]));
    pdf.catalog_mut().set("Metadata", filler);
    let mut app = open("Compress PDF", &pdf.save(dir.path(), "report.pdf"));
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));

    choose(&mut app, "Size per page");
    assert!(app.query_by_label("Now 245 KB per page on average.").is_some());
    click(&mut app, "Smaller");
    save(&mut app, "Export");

    assert!(app.query_by_label_contains("The largest page takes 1 KB.").is_some());
    assert_eq!(texts(dir.path().join("report compressed.pdf")), PAGES);
}

#[test]
fn compress_says_when_the_pages_are_small_enough_already() {
    let dir = TempDir::new().unwrap();
    let mut app = open("Compress PDF", &tight_report(&dir));
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));

    choose(&mut app, "Size per page");

    click(&mut app, "Export");
    wait_until(&mut app, |app| app.query_by_label_contains("smaller than that already").is_some());

    assert!(!dir.path().join("tight compressed.pdf").exists());
}

#[test]
fn a_pdf_that_can_not_get_smaller_is_not_saved_again() {
    let dir = TempDir::new().unwrap();
    let mut app = open("Compress PDF", &tight_report(&dir));
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));

    click(&mut app, "Export");
    wait_until(&mut app, |app| app.query_by_label_contains("about as small as it gets").is_some());

    assert!(!dir.path().join("tight compressed.pdf").exists());
}

#[test]
fn a_password_can_not_be_brought_back_with_undo() {
    let dir = TempDir::new().unwrap();
    let mut app = open("Remove password", &encrypted("letmein").save(dir.path(), "locked.pdf"));
    wait_until(&mut app, |app| app.query_by_label("Password").is_some());
    app.get_by_role(Role::PasswordInput).focus();
    app.run_steps(2);
    for part in ["let", "me", "in"] {
        app.get_by_role(Role::PasswordInput).type_text(part);
        app.run_steps(40);
    }

    let another = encrypted("other").save(dir.path(), "another.pdf");
    drop_on(&mut app, &[another]);
    wait_until(&mut app, |app| app.query_by_label("Type its password first.").is_some());
    app.get_by_role(Role::PasswordInput).focus();
    app.run_steps(2);
    app.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    app.run_steps(4);

    assert!(app.query_by_label("Type its password first.").is_some(), "the field is still empty");
}

#[test]
fn another_pdf_starts_without_the_pages_typed_before() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Split PDF", &dir);
    app.get_by_role_and_label(Role::TextInput, "Pages, such as 1-3, 7").focus();
    app.run_steps(2);
    app.get_by_role_and_label(Role::TextInput, "Pages, such as 1-3, 7").type_text("9");
    app.run_steps(4);
    assert!(app.query_by_label_contains("pages 1 to 4").is_some());

    let longer = TestPdf::with_pages(&["Page"; 10]).save(dir.path(), "longer.pdf");
    drop_on(&mut app, &[longer]);
    wait_until(&mut app, |app| has_button(app, "5. Page 5"));

    assert!(app.query_by_label_contains("pages 1 to").is_none());
}

const MORE: &str = "More ways to export";
const SMALLEST: &str = "Smallest: Images lose some detail";
const BALANCED: &str = "Balanced: Good on screens and on paper";
const SHARPEST: &str = "Sharpest: For printing";

/// Opens the menu of the Export button, chooses from it and waits for the result.
fn export_as(app: &mut App, title: &str) {
    click(app, MORE);
    app.run_steps(4);
    save(app, title);
}

/// A photo with so much detail that JPG can't make it small without leaving some out.
fn photo(dir: &TempDir, name: &str) -> PathBuf {
    let mut seed = 1_u32;
    let noise = RgbImage::from_fn(1200, 1600, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [red, green, blue, _] = seed.to_be_bytes();
        Rgb([red, green, blue])
    });
    let path = dir.path().join(name);
    noise.save(&path).unwrap();
    path
}

/// Makes a PDF called "images.pdf" with a photo on each page.
fn photo_pdf(dir: &TempDir, pages: usize) -> PathBuf {
    let photos: Vec<PathBuf> = (0..pages).map(|page| photo(dir, &format!("{page}.jpg"))).collect();
    let mut app = open_app();
    drop_on(&mut app, &photos);
    let button = if pages == 1 { "Export 1 page" } else { "Export 2 pages" };
    wait_until(&mut app, |app| has_button(app, button));
    save(&mut app, button);
    dir.path().join("images.pdf")
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().len()
}

/// Width and height of each page.
fn page_sizes(path: &Path) -> Vec<String> {
    let doc = Document::load(path).unwrap();
    (1..=doc.get_pages().len() as u32)
        .map(|page| format!("{:?}", page_dict(&doc, page).get(b"MediaBox").unwrap()))
        .collect()
}

#[test]
fn every_tool_exports_and_all_but_compress_offer_more_ways() {
    let dir = TempDir::new().unwrap();
    for (tool, button) in [
        ("Split PDF", "Export"),
        ("Organize pages", "Export 4 pages"),
        ("Compress PDF", "Export"),
        ("PDF to images", "Export 4 images"),
        ("Remove password", "Export"),
    ] {
        let app = open_report(tool, &dir);
        assert!(has_button(&app, button), "{tool}: {:?}", buttons(&app));
        assert_eq!(has_button(&app, MORE), tool != "Compress PDF", "{tool}");
    }
    for tool in ["Merge PDF", "Images to PDF"] {
        let mut app = open_app();
        let card = buttons(&app).into_iter().find(|label| label.starts_with(&format!("{tool}: ")));
        click(&mut app, &card.unwrap());
        let photos = [photo(&dir, "1.jpg"), photo(&dir, "2.jpg")];
        let pdfs = [dir.path().join("report.pdf"), dir.path().join("report.pdf")];
        drop_on(&mut app, if tool == "Merge PDF" { &pdfs } else { &photos });
        let button = if tool == "Merge PDF" { "Export 8 pages" } else { "Export 2 pages" };
        wait_until(&mut app, |app| has_button(app, button));
        assert!(has_button(&app, MORE), "{tool}");
    }
}

#[test]
fn a_compressed_export_is_smaller_and_keeps_the_page_size() {
    let dir = TempDir::new().unwrap();
    let photo = photo(&dir, "photo.jpg");
    let mut app = open_app();
    drop_on(&mut app, &[photo]);
    wait_until(&mut app, |app| has_button(app, "Export 1 page"));
    save(&mut app, "Export 1 page");
    let full = dir.path().join("images.pdf");
    let before = size(&full);
    let pages = page_sizes(&full);

    click(&mut app, "Keep editing");
    click(&mut app, MORE);
    click(&mut app, SMALLEST);
    // It asks about the file from before, and remembers that this one should be compressed.
    assert!(app.query_by_label("images.pdf is already in this folder.").is_some());
    save(&mut app, "Keep both");

    let compressed = dir.path().join("images (2).pdf");
    assert!(app.query_by_label_contains("% smaller.").is_some());
    assert!(size(&compressed) < before / 2, "{} of {before}", size(&compressed));
    assert_eq!(page_sizes(&compressed), pages);
    assert_eq!(size(&full), before, "the first one is untouched");
}

#[test]
fn a_file_that_can_not_get_smaller_is_exported_anyway() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Split PDF", &dir);
    click(&mut app, "2. Page 2");

    export_as(&mut app, BALANCED);

    assert!(app.query_by_label_contains("so it was exported in full quality").is_some());
    assert_eq!(texts(dir.path().join("report pages.pdf")), ["Two"]);
}

#[test]
fn equal_parts_can_be_compressed() {
    let dir = TempDir::new().unwrap();
    let input = photo_pdf(&dir, 2);
    let mut app = open("Split PDF", &input);
    wait_until(&mut app, |app| has_button(app, "2. Page 2"));
    choose(&mut app, "Equal parts");

    export_as(&mut app, SMALLEST);

    let parts: Vec<PathBuf> = std::fs::read_dir(dir.path().join("images pages"))
        .unwrap()
        .map(|part| part.unwrap().path())
        .collect();
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().map(|part| size(part)).sum::<u64>() < size(&input) / 2);
    let left_behind = std::fs::read_dir(dir.path()).unwrap().flatten();
    assert!(
        left_behind.into_iter().all(|file| !file.file_name().to_string_lossy().starts_with("unfinished"))
    );
}

#[test]
fn compressed_images_keep_their_dimensions() {
    let dir = TempDir::new().unwrap();
    let mut app = open("PDF to images", &photo_pdf(&dir, 1));
    wait_until(&mut app, |app| has_button(app, "Export 1 image"));
    choose(&mut app, "JPG");
    save(&mut app, "Export 1 image");
    let full = dir.path().join("images pages.jpg");

    click(&mut app, "Keep editing");
    click(&mut app, MORE);
    click(&mut app, SMALLEST);
    save(&mut app, "Keep both");

    let compressed = dir.path().join("images pages (2).jpg");
    assert_eq!(image::image_dimensions(&compressed).unwrap(), image::image_dimensions(&full).unwrap());
    assert!(size(&compressed) < size(&full), "{} of {}", size(&compressed), size(&full));
}

/// A page of thin lines, which PNG stores in very little space and JPG does not.
fn striped_pdf() -> TestPdf {
    let mut pdf = TestPdf::with_pages(&["Lines"]);
    let lines: String = (0..200).map(|line| format!("{} 0 1.3 800 re f\n", line * 3)).collect();
    let content = pdf.doc.add_object(Stream::new(Dictionary::new(), lines.into_bytes()));
    let page = pdf.doc.page_iter().next().unwrap();
    pdf.doc.get_dictionary_mut(page).unwrap().set("Contents", content);
    pdf
}

#[test]
fn a_compressed_image_that_is_larger_than_the_png_is_not_kept_quiet() {
    let dir = TempDir::new().unwrap();
    let mut app = open("PDF to images", &striped_pdf().save(dir.path(), "report.pdf"));
    wait_until(&mut app, |app| has_button(app, "Export 1 image"));

    export_as(&mut app, SHARPEST);

    assert!(dir.path().join("report pages.jpg").exists());
    assert!(app.query_by_label_contains("This did not get smaller").is_some());
}
