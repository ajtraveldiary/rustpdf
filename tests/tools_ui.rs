//! Uses each tool from its button on Home to the file it makes.

mod common;
#[path = "common/window.rs"]
mod window;

use std::path::{Path, PathBuf};

use common::{TestPdf, encrypted, page_dict, page_text};
use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers, OutputCommand};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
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
    save(&mut app, "Save 2 pages");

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
    save(&mut app, "Save 3 pages");

    assert_eq!(texts(dir.path().join("report pages.pdf")), ["One", "Three", "Four"]);
}

#[test]
fn split_cuts_a_pdf_into_equal_parts() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Split PDF", &dir);

    choose(&mut app, "Equal parts");
    click(&mut app, "More pages");
    save(&mut app, "Make 2 PDFs");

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
    save(&mut app, "Save 3 pages");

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
    assert!(!has_button(&app, "Save 4 pages"));

    click(&mut app, "Undo (Ctrl+Z)");
    assert!(has_button(&app, "Save 4 pages"));
    click(&mut app, "Remove page 2");
    click(&mut app, "Turn all right");
    click(&mut app, "Start over");

    assert!(has_button(&app, "Save 4 pages"));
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
    click(&mut app, "Save unlocked copy");
    wait_until(&mut app, |app| app.query_by_label_contains("That password does not open").is_some());
    assert!(!output.exists());
    type_password(&mut app, "mein");
    save(&mut app, "Save unlocked copy");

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
    wait_until(&mut app, |app| has_button(app, "Make PDF, 1 page"));
    save(&mut app, "Make PDF, 1 page");
    let made = dir.path().join("images.pdf");
    let mut app = open("PDF to images", &made);
    wait_until(&mut app, |app| has_button(app, "Save 1 image"));
    choose(&mut app, "JPG");
    save(&mut app, "Save 1 image");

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

    save(&mut app, "Compress");

    assert!(app.query_by_label_contains("% smaller.").is_some());
    assert_eq!(texts(dir.path().join("report compressed.pdf")), PAGES);
}

#[test]
fn a_pdf_that_can_not_get_smaller_is_not_saved_again() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("tight.pdf");
    let mut pdf = TestPdf::with_pages(&PAGES);
    pdf.doc.compress();
    pdf.doc.save_modern(&mut std::fs::File::create(&input).unwrap()).unwrap();
    let mut app = open("Compress PDF", &input);
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));

    click(&mut app, "Compress");
    wait_until(&mut app, |app| app.query_by_label_contains("about as small as it gets").is_some());

    assert!(!dir.path().join("tight compressed.pdf").exists());
}

fn needs_something(app: &Harness<'_, ToolkitApp>) -> bool {
    has_button(app, "Download Tesseract")
}

fn can_start(app: &Harness<'_, ToolkitApp>) -> bool {
    !app.get_by_role_and_label(Role::Button, "Make searchable").accesskit_node().is_disabled()
}

#[test]
fn searchable_scans_says_what_is_missing_or_gets_to_work() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Searchable scans", &dir);

    wait_until(&mut app, |app| needs_something(app) || can_start(app));
    let is_ready = can_start(&app);

    assert!(has_button(&app, "Make searchable"));
    let engine = toolkit::tools::ocr_pdf::Engine::find();
    let knows = |language| engine.as_ref().is_some_and(|engine| engine.knows(language));
    use toolkit::tools::ocr_pdf::Language::{English, Malayalam};
    assert_eq!(is_ready, knows(English) && knows(Malayalam));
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

#[test]
fn the_text_of_a_scan_can_be_copied() {
    use toolkit::tools::ocr_pdf::Language::{English, Malayalam};
    let engine = toolkit::tools::ocr_pdf::Engine::find();
    if !engine.is_some_and(|engine| engine.knows(English) && engine.knows(Malayalam)) {
        eprintln!("skipped: Tesseract with Malayalam is not installed");
        return;
    }
    let dir = TempDir::new().unwrap();
    let mut app = open_report("Searchable scans", &dir);
    wait_until(&mut app, can_start);

    save(&mut app, "Make searchable");

    assert!(!has_button(&app, "Show in folder"));
    app.get_by_role_and_label(Role::Button, "Copy text").click();
    let mut copied = String::new();
    for _ in 0..4 {
        app.step();
        for command in &app.output().platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                copied.clone_from(text);
            }
        }
    }
    assert!(copied.contains("Three"), "{copied:?}");
}
