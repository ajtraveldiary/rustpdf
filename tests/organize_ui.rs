//! Merges, splits and rearranges PDFs the way a person would, in the whole window without opening one.

mod common;
#[path = "common/window.rs"]
mod window;

use std::path::{Path, PathBuf};

use common::{TestPdf, page_dict, page_text};
use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use image::{Rgb, RgbImage};
use lopdf::{Document, Object};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;
use toolkit::recent::RecentFiles;
use window::{buttons, click, drop_on, has_button, open_app, open_app_with, wait_until};

const SMALLEST_WINDOW: Vec2 = vec2(760.0, 540.0);
const FILE_NAME: &str = "Export as";
const PAGE_NUMBERS: &str = "Pages, such as 1-3, 7";

type App = Harness<'static, ToolkitApp>;

fn drop_files(app: &mut Harness<'_, ToolkitApp>, paths: &[PathBuf]) {
    drop_on(app, paths);
    wait_until(app, |app| !cards(app).iter().any(|card| card.contains("Reading")));
}

/// The cards on the table, in order, as a screen reader would read them.
fn cards(app: &Harness<'_, ToolkitApp>) -> Vec<String> {
    let mut cards: Vec<String> = buttons(app).into_iter().filter(|label| label.contains(".pdf, ")).collect();
    cards.sort();
    cards
}

fn drag_card(app: &mut Harness<'_, ToolkitApp>, from: &str, to: &str) {
    let start = app.get_by_label_contains(&format!("{from}, ")).rect().center();
    let end = app.get_by_label_contains(&format!("{to}, ")).rect().center();
    app.hover_at(start);
    app.step();
    app.drag_at(start);
    app.step();
    for part in 1..=5 {
        app.hover_at(start + (end - start) * (part as f32 / 5.0));
        app.step();
    }
    app.run_steps(4);
}

fn release(app: &mut Harness<'_, ToolkitApp>, at: &str) {
    let end = app.get_by_label_contains(&format!("{at}, ")).rect().center();
    app.drop_at(end);
    app.run_steps(8);
}

fn type_in(app: &mut Harness<'_, ToolkitApp>, field: &str, text: &str) {
    app.get_by_role_and_label(Role::TextInput, field).focus();
    app.run_steps(2);
    app.key_press_modifiers(Modifiers::COMMAND, Key::A);
    app.get_by_role_and_label(Role::TextInput, field).type_text(text);
    app.run_steps(4);
}

fn type_name(app: &mut Harness<'_, ToolkitApp>, name: &str) {
    type_in(app, FILE_NAME, name);
}

fn name_in_field(app: &App) -> String {
    app.get_by_role_and_label(Role::TextInput, FILE_NAME).value().unwrap_or_default()
}

fn choose(app: &mut App, title: &str) {
    app.query_all_by_role(Role::RadioButton)
        .find(|node| format!("{node:?}").contains(title))
        .unwrap_or_else(|| panic!("no choice called {title}"))
        .click();
    app.run_steps(4);
}

/// Presses the button that exports, and waits for the result.
fn save(app: &mut App, button: &str) {
    click(app, button);
    wait_until(app, |app| has_button(app, "Show in folder"));
}

/// Opens the menu of the Export button, chooses from it and waits for the result.
fn export_as(app: &mut App, title: &str) {
    click(app, "More ways to export");
    app.run_steps(4);
    save(app, title);
}

fn texts(path: PathBuf) -> Vec<String> {
    let doc = Document::load(path).unwrap();
    (1..=doc.get_pages().len() as u32).map(|page| page_text(&doc, page)).collect()
}

/// The app with one PDF of four pages, which opens as its pages.
fn open_report(dir: &TempDir) -> App {
    let mut app = open_app();
    let pages = ["One", "Two", "Three", "Four"];
    drop_on(&mut app, &[TestPdf::with_pages(&pages).save(dir.path(), "report.pdf")]);
    wait_until(&mut app, |app| has_button(app, "4. Page 4"));
    app
}

fn page_count(path: &Path) -> usize {
    lopdf::Document::load(path).unwrap().get_pages().len()
}

/// One PDF per name, with as many pages as its position: a.pdf has 1, b.pdf has 2...
fn sample_pdfs(dir: &TempDir, names: &[&str]) -> Vec<PathBuf> {
    let texts = ["one", "two", "three", "four", "five"];
    (1..)
        .zip(names)
        .map(|(count, name)| TestPdf::with_pages(&texts[..count]).save(dir.path(), name))
        .collect()
}

fn app_with_three_pdfs(dir: &TempDir) -> Harness<'static, ToolkitApp> {
    let mut app = open_app();
    drop_files(&mut app, &sample_pdfs(dir, &["a.pdf", "b.pdf", "c.pdf"]));
    app
}

#[test]
fn dropped_pdfs_lie_on_the_table_in_order() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    click(&mut app, "Organize PDF: Merge, split, rearrange");
    assert!(app.query_by_label("Drop PDFs here").is_some());

    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf", "c.pdf"]));

    assert_eq!(cards(&app), ["1. a.pdf, 1 page", "2. b.pdf, 2 pages", "3. c.pdf, 3 pages"]);
    assert!(has_button(&app, "Export 6 pages"));
}

#[test]
fn dragging_a_card_moves_the_pdf() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    drag_card(&mut app, "a.pdf", "c.pdf");
    assert_eq!(cards(&app), ["1. b.pdf, 2 pages", "2. c.pdf, 3 pages", "3. a.pdf, 1 page"], "while dragging");
    release(&mut app, "a.pdf");
    assert_eq!(cards(&app), ["1. b.pdf, 2 pages", "2. c.pdf, 3 pages", "3. a.pdf, 1 page"], "after dropping");

    app.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    app.run_steps(4);
    assert_eq!(cards(&app)[0], "1. a.pdf, 1 page", "undo puts it back");
}

#[test]
fn escape_cancels_a_drag() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    drag_card(&mut app, "a.pdf", "c.pdf");

    app.key_press(Key::Escape);
    app.run_steps(2);
    release(&mut app, "b.pdf");

    assert_eq!(cards(&app), ["1. a.pdf, 1 page", "2. b.pdf, 2 pages", "3. c.pdf, 3 pages"]);
}

#[test]
fn a_focused_card_answers_to_the_keyboard() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    app.get_by_label_contains("a.pdf, ").focus();
    app.run_steps(2);

    app.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
    app.run_steps(4);
    assert_eq!(cards(&app)[..2], ["1. b.pdf, 2 pages", "2. a.pdf, 1 page"]);

    app.key_press(Key::Delete);
    app.run_steps(4);
    assert_eq!(cards(&app), ["1. b.pdf, 2 pages", "2. c.pdf, 3 pages"]);
}

#[test]
fn files_that_cannot_be_shown_say_why() {
    let dir = TempDir::new().unwrap();
    let broken = dir.path().join("broken.pdf");
    std::fs::write(&broken, "this is not a PDF").unwrap();
    let text = dir.path().join("notes.txt");
    let mut app = open_app();

    drop_files(&mut app, &[broken.clone(), text]);
    assert_eq!(cards(&app), ["1. broken.pdf, Damaged or missing"]);
    assert!(app.query_by_label("1 PDF can't be opened.").is_some());
    assert!(app.query_by_label("Left out 1 file: only PDFs can be added.").is_some());

    drop_files(&mut app, &[broken]);
    assert!(app.query_by_label("2 PDFs can't be opened.").is_some());
}

#[test]
fn a_long_list_fits_in_a_small_window() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    app.set_size(SMALLEST_WINDOW);
    let one = sample_pdfs(&dir, &["a.pdf"]);

    drop_files(&mut app, &vec![one[0].clone(); 60]);

    assert_eq!(cards(&app).len(), 60);
    let window = Rect::from_min_size(Pos2::ZERO, SMALLEST_WINDOW);
    for label in ["Export 60 pages", "Add", "Sort by name", "Change", "Start over"] {
        let button = app.get_by_role_and_label(Role::Button, label).rect();
        assert!(window.contains_rect(button), "{label} is off screen: {button:?}");
    }
}

#[test]
fn the_keyboard_keeps_its_place() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    app.key_press(Key::ArrowRight);
    app.run_steps(4);
    assert!(
        app.get_by_label_contains("a.pdf, ").is_focused(),
        "the first arrow press starts at the first card"
    );

    app.key_press(Key::Delete);
    app.run_steps(4);
    assert!(app.get_by_label_contains("b.pdf, ").is_focused(), "after removing a card");
}

#[test]
fn every_card_has_a_close_mark() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    let mark = |name: &str| format!("Remove {name}");
    // The mouse has not been near the cards yet.
    assert!(["a.pdf", "b.pdf", "c.pdf"].iter().all(|name| has_button(&app, &mark(name))));

    let at = app.get_by_label(&mark("b.pdf")).rect().center();
    app.hover_at(at);
    app.step();
    app.drag_at(at);
    app.drop_at(at);
    app.run_steps(4);

    assert_eq!(cards(&app), ["1. a.pdf, 1 page", "2. c.pdf, 3 pages"]);
    assert!(dir.path().join("b.pdf").exists());
}

#[test]
fn arrow_keys_go_from_card_to_card() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    for name in ["a.pdf, ", "b.pdf, ", "c.pdf, "] {
        app.key_press(Key::ArrowRight);
        app.run_steps(4);
        assert!(app.get_by_label_contains(name).is_focused(), "{name}");
    }
    for name in ["b.pdf, ", "a.pdf, "] {
        app.key_press(Key::ArrowLeft);
        app.run_steps(4);
        assert!(app.get_by_label_contains(name).is_focused(), "back to {name}");
    }
}

#[test]
fn undo_leaves_the_list_alone_when_it_should() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    app.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    app.run_steps(4);
    assert_eq!(cards(&app).len(), 3, "Ctrl+Shift+Z means redo elsewhere");

    click(&mut app, "1. a.pdf, 1 page");
    click(&mut app, "Look at Page 1");
    assert!(app.query_by_label("Page 1 of 6").is_some());
    app.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    app.run_steps(4);
    assert!(app.query_by_label("Page 1 of 6").is_some(), "the desk is out of sight");
}

#[test]
fn pdfs_dropped_on_home_open_in_organize() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    assert!(app.query_by_label("What do you need to do?").is_some());

    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf"]));

    assert_eq!(cards(&app).len(), 2);
}

#[test]
fn merging_saves_next_to_the_first_pdf_and_is_remembered() {
    let dir = TempDir::new().unwrap();
    let store = dir.path().join("app").join("recent.tsv");
    let mut app = open_app_with(RecentFiles::load(store.clone()));
    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf"]));

    type_name(&mut app, "Loan papers");
    click(&mut app, "Export 3 pages");
    // The result has to arrive even while another screen is open.
    click(&mut app, "Home");
    let row = "Open Loan papers.pdf, From 2 PDFs, 3 pages, Just now";
    wait_until(&mut app, |app| has_button(app, row));
    assert_eq!(page_count(&dir.path().join("Loan papers.pdf")), 3);

    click(&mut app, "Organize PDF");
    assert!(app.query_by_label("Exported Loan papers.pdf").is_some());
    click(&mut app, "Keep editing");
    assert!(has_button(&app, "Export 3 pages"));

    let mut reopened = open_app_with(RecentFiles::load(store.clone()));
    reopened.run_steps(2);
    assert!(has_button(&reopened, row));
    click(&mut reopened, "Clear list");
    assert!(!has_button(&reopened, row));
    assert!(RecentFiles::load(store).files().is_empty());
}

#[test]
fn a_file_is_never_replaced_without_asking() {
    let dir = TempDir::new().unwrap();
    let taken = dir.path().join("merged.pdf");
    std::fs::write(&taken, "mine").unwrap();
    let mut app = open_app();
    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf"]));

    click(&mut app, "Export 3 pages");
    assert!(app.query_by_label("merged.pdf is already in this folder.").is_some());
    assert_eq!(std::fs::read(&taken).unwrap(), b"mine");

    click(&mut app, "Keep both");
    wait_until(&mut app, |app| app.query_by_label("Exported merged (2).pdf").is_some());
    assert_eq!(std::fs::read(&taken).unwrap(), b"mine");
    assert_eq!(page_count(&dir.path().join("merged (2).pdf")), 3);

    click(&mut app, "Keep editing");
    click(&mut app, "Export 3 pages");
    click(&mut app, "Replace");
    wait_until(&mut app, |app| app.query_by_label("Exported merged.pdf").is_some());
    assert_eq!(page_count(&taken), 3);
}

#[test]
fn a_failed_merge_says_why_and_can_be_tried_again() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf"]));

    type_name(&mut app, "a");
    click(&mut app, "Export 3 pages");
    click(&mut app, "Replace");

    let reason = "a.pdf is one of the originals. Save the result under another name.";
    wait_until(&mut app, |app| app.query_by_label(reason).is_some());
    assert_eq!(page_count(&dir.path().join("a.pdf")), 1, "the original is untouched");
    assert!(has_button(&app, "Export 3 pages"));
}

#[test]
fn a_name_windows_cannot_use_stops_the_merge() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    type_name(&mut app, "what?");

    assert!(app.query_by_label_contains("A file name can't contain").is_some());
    assert!(app.get_by_role_and_label(Role::Button, "Export 6 pages").accesskit_node().is_disabled());
}

#[test]
fn undo_while_typing_a_name_leaves_the_list_alone() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    type_name(&mut app, "typed");

    app.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    app.run_steps(4);

    assert_eq!(cards(&app).len(), 3);
}

#[test]
fn the_pages_that_were_clicked_are_exported() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);

    click(&mut app, "Pick none");
    assert!(app.query_by_label("Pick at least one page.").is_some());
    click(&mut app, "2. Page 2");
    click(&mut app, "4. Page 4");
    save(&mut app, "Export 2 pages");

    assert_eq!(texts(dir.path().join("report edited.pdf")), ["Two", "Four"]);
}

#[test]
fn the_pages_that_were_typed_are_exported() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);

    type_in(&mut app, PAGE_NUMBERS, "1, 3-4");
    assert!(has_button(&app, "Export 3 pages"));
    type_in(&mut app, PAGE_NUMBERS, " ");
    assert!(has_button(&app, "Export 4 pages"), "an empty field means every page");
    type_in(&mut app, PAGE_NUMBERS, "1, 3-4");
    save(&mut app, "Export 3 pages");

    assert_eq!(texts(dir.path().join("report edited.pdf")), ["One", "Three", "Four"]);
}

#[test]
fn a_page_that_was_removed_can_not_be_typed() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    click(&mut app, "Remove page 2 of report.pdf");

    type_in(&mut app, PAGE_NUMBERS, "1-3");

    assert!(app.query_by_label_contains("You removed page 2").is_some());
    assert!(!has_button(&app, "Export 3 pages"));
}

#[test]
fn a_pdf_can_be_cut_into_equal_parts() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);

    choose(&mut app, "Equal parts");
    click(&mut app, "More pages");
    assert!(has_button(&app, "3. Page 3, In PDF 2"));
    save(&mut app, "Export 2 PDFs");

    let folder = dir.path().join("report parts");
    assert_eq!(texts(folder.join("report, pages 1-2.pdf")), ["One", "Two"]);
    assert_eq!(texts(folder.join("report, pages 3-4.pdf")), ["Three", "Four"]);
}

#[test]
fn pages_can_be_turned_and_removed() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    assert!(app.query_by_label("Nothing has been changed yet.").is_some());

    click(&mut app, "Remove page 1 of report.pdf");
    click(&mut app, "Turn Page 3 right");
    save(&mut app, "Export 3 pages");

    let path = dir.path().join("report edited.pdf");
    let doc = Document::load(&path).unwrap();
    assert_eq!(texts(path), ["Two", "Three", "Four"]);
    let rotation = |page| page_dict(&doc, page).get(b"Rotate").and_then(Object::as_i64).ok();
    assert_eq!([rotation(1), rotation(2), rotation(3)], [None, Some(90), None]);
}

#[test]
fn everything_can_be_taken_back() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    click(&mut app, "Remove page 2 of report.pdf");
    assert!(!has_button(&app, "Export 4 pages"));

    click(&mut app, "Undo (Ctrl+Z)");
    assert!(has_button(&app, "Export 4 pages"));
    click(&mut app, "Remove page 2 of report.pdf");
    click(&mut app, "Turn all right");
    click(&mut app, "Start over");

    assert!(has_button(&app, "Export 4 pages"));
    assert!(app.query_by_label("Nothing has been changed yet.").is_some());
}

#[test]
fn another_pdf_starts_without_the_pages_typed_before() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    type_in(&mut app, PAGE_NUMBERS, "9");
    assert!(app.query_by_label_contains("pages 1 to 4").is_some());

    click(&mut app, "Remove everything");
    let longer = TestPdf::with_pages(&["Page"; 10]).save(dir.path(), "longer.pdf");
    drop_on(&mut app, &[longer]);
    wait_until(&mut app, |app| has_button(app, "5. Page 5"));

    assert!(app.query_by_label_contains("pages 1 to").is_none());
    assert!(has_button(&app, "Export 10 pages"));
}

#[test]
fn a_file_that_can_not_get_smaller_is_exported_anyway() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    type_in(&mut app, PAGE_NUMBERS, "2");

    export_as(&mut app, "Balanced: Good on screens and on paper");

    assert!(app.query_by_label_contains("so it was exported in full quality").is_some());
    assert_eq!(texts(dir.path().join("report edited.pdf")), ["Two"]);
}

#[test]
fn equal_parts_can_be_compressed() {
    let dir = TempDir::new().unwrap();
    let input = photo_pdf(&dir);
    let mut app = open_app();
    drop_on(&mut app, std::slice::from_ref(&input));
    wait_until(&mut app, |app| has_button(app, "2. Page 2"));
    choose(&mut app, "Equal parts");

    export_as(&mut app, "Smallest: Images lose some detail");

    let size = |path: &Path| std::fs::metadata(path).unwrap().len();
    let parts: Vec<PathBuf> = std::fs::read_dir(dir.path().join("images parts"))
        .unwrap()
        .map(|part| part.unwrap().path())
        .collect();
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().map(|part| size(part)).sum::<u64>() < size(&input) / 2);
    let mut left = std::fs::read_dir(dir.path()).unwrap().flatten();
    assert!(left.all(|file| !file.file_name().to_string_lossy().starts_with("unfinished")));
}

/// A PDF called "images.pdf" with two photos, which have so much detail that JPG can't make them small
/// without leaving some out.
fn photo_pdf(dir: &TempDir) -> PathBuf {
    let mut seed = 1_u32;
    let photos: Vec<PathBuf> = ["1.jpg", "2.jpg"]
        .iter()
        .map(|name| {
            let noise = RgbImage::from_fn(1200, 1600, |_, _| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [red, green, blue, _] = seed.to_be_bytes();
                Rgb([red, green, blue])
            });
            let path = dir.path().join(name);
            noise.save(&path).unwrap();
            path
        })
        .collect();
    let mut app = open_app();
    drop_on(&mut app, &photos);
    wait_until(&mut app, |app| has_button(app, "Export 2 pages"));
    save(&mut app, "Export 2 pages");
    dir.path().join("images.pdf")
}

#[test]
fn pages_of_two_pdfs_can_be_mixed() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    let files = [
        TestPdf::with_pages(&["A1", "A2"]).save(dir.path(), "a.pdf"),
        TestPdf::with_pages(&["B1", "B2"]).save(dir.path(), "b.pdf"),
    ];
    drop_files(&mut app, &files);

    click(&mut app, "2. b.pdf, 2 pages");
    click(&mut app, "1. a.pdf, 2 pages");
    assert!(has_button(&app, "3. Page 1, b.pdf"));
    app.get_by_role_and_label(Role::Button, "4. Page 2, b.pdf").focus();
    app.run_steps(2);
    for _ in 0..2 {
        app.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
        app.run_steps(4);
    }
    click(&mut app, "4. Page 1, b.pdf");
    save(&mut app, "Export 3 pages");

    assert_eq!(texts(dir.path().join("merged.pdf")), ["A1", "B2", "A2"]);
}

#[test]
fn several_pdfs_can_be_cut_into_equal_parts_together() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    choose(&mut app, "Equal parts");
    click(&mut app, "More pages");
    save(&mut app, "Export 3 PDFs");

    let folder = dir.path().join("merged");
    assert_eq!(texts(folder.join("merged, part 1.pdf")), ["one", "one"]);
    assert_eq!(texts(folder.join("merged, part 2.pdf")), ["two", "one"]);
    assert_eq!(texts(folder.join("merged, part 3.pdf")), ["two", "three"]);
}

#[test]
fn a_pdf_that_was_only_opened_becomes_a_stack_when_another_comes() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    assert!(app.query_by_role_and_label(Role::TextInput, PAGE_NUMBERS).is_some());

    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf"]));

    assert_eq!(cards(&app), ["1. report.pdf, 4 pages", "2. a.pdf, 1 page"]);
    assert!(app.query_by_role_and_label(Role::TextInput, PAGE_NUMBERS).is_none(), "of which PDF?");
}

#[test]
fn starting_over_makes_stacks_of_several_pdfs_again() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    click(&mut app, "3. c.pdf, 3 pages");
    click(&mut app, "Remove page 2 of c.pdf");
    assert!(has_button(&app, "Export 5 pages"));

    click(&mut app, "Start over");

    assert_eq!(cards(&app), ["1. a.pdf, 1 page", "2. b.pdf, 2 pages", "3. c.pdf, 3 pages"]);
}

#[test]
fn a_typed_name_stays_and_a_suggested_one_follows_the_work() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    assert_eq!(name_in_field(&app), "report edited");
    let more = sample_pdfs(&dir, &["a.pdf", "b.pdf"]);
    drop_files(&mut app, &more[..1]);
    assert_eq!(name_in_field(&app), "merged");

    type_name(&mut app, "Loan papers");
    drop_files(&mut app, &more[1..]);
    assert_eq!(name_in_field(&app), "Loan papers");

    click(&mut app, "Remove everything");
    drop_files(&mut app, &more[1..]);
    wait_until(&mut app, |app| has_button(app, "2. Page 2"));
    assert_eq!(name_in_field(&app), "b edited");
}

#[test]
fn a_pdf_that_is_locked_says_what_to_do() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();

    drop_files(&mut app, &[common::encrypted("letmein").save(dir.path(), "locked.pdf")]);

    assert_eq!(cards(&app), ["1. locked.pdf, Locked"]);
    assert!(app.query_by_label_contains("Make a copy with Remove password").is_some());
}

#[test]
fn the_next_pdf_starts_without_the_choices_for_the_last_one() {
    let dir = TempDir::new().unwrap();
    let mut app = open_report(&dir);
    choose(&mut app, "Equal parts");
    click(&mut app, "More pages");
    assert!(has_button(&app, "Export 2 PDFs"));

    click(&mut app, "Remove everything");
    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf"])[1..]);
    wait_until(&mut app, |app| has_button(app, "2. Page 2"));

    assert!(has_button(&app, "Export 2 pages"));
}
