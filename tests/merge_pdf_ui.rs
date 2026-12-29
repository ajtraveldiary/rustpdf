//! Drives the whole window the way a person would, without opening one.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TestPdf;
use eframe::egui::accesskit::Role;
use eframe::egui::{DroppedFile, Key, Modifiers, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;
use toolkit::recent::RecentFiles;

const PATIENCE: Duration = Duration::from_secs(20);
const SMALLEST_WINDOW: Vec2 = vec2(760.0, 540.0);

#[derive(Debug)]
struct FileFromExplorer(PathBuf);

impl DroppedFile for FileFromExplorer {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

fn open_app() -> Harness<'static, ToolkitApp> {
    open_app_with(RecentFiles::default())
}

fn open_app_with(recent: RecentFiles) -> Harness<'static, ToolkitApp> {
    Harness::builder().with_size(vec2(1280.0, 800.0)).build_eframe(|cc| ToolkitApp::new(&cc.egui_ctx, recent))
}

fn drop_files(app: &mut Harness<'_, ToolkitApp>, paths: &[PathBuf]) {
    app.input_mut().dropped_files =
        paths.iter().map(|path| Arc::new(FileFromExplorer(path.clone())) as _).collect();
    app.step();
    wait_until(app, |app| !cards(app).iter().any(|card| card.contains("Reading")));
}

/// Pages are read on other threads, so results arrive a few frames later.
fn wait_until(app: &mut Harness<'_, ToolkitApp>, ready: impl Fn(&Harness<'_, ToolkitApp>) -> bool) {
    let start = Instant::now();
    while !ready(app) {
        assert!(start.elapsed() < PATIENCE, "nothing happened; cards: {:?}", cards(app));
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(8);
}

/// The cards on the table, in order, as a screen reader would read them.
fn cards(app: &Harness<'_, ToolkitApp>) -> Vec<String> {
    let mut cards: Vec<String> = app
        .query_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.contains(".pdf, "))
        .collect();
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

fn has_button(app: &Harness<'_, ToolkitApp>, label: &str) -> bool {
    app.query_by_role_and_label(Role::Button, label).is_some()
}

fn click(app: &mut Harness<'_, ToolkitApp>, label: &str) {
    app.get_by_role_and_label(Role::Button, label).click();
    app.run_steps(4);
}

fn type_name(app: &mut Harness<'_, ToolkitApp>, name: &str) {
    app.get_by_role(Role::TextInput).focus();
    app.run_steps(2);
    app.key_press_modifiers(Modifiers::COMMAND, Key::A);
    app.get_by_role(Role::TextInput).type_text(name);
    app.run_steps(4);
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
    click(&mut app, "Merge PDF: Join PDFs into one");
    assert!(app.query_by_label("Drop PDFs here").is_some());

    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf", "c.pdf"]));

    assert_eq!(cards(&app), ["1. a.pdf, 1 page", "2. b.pdf, 2 pages", "3. c.pdf, 3 pages"]);
    assert!(has_button(&app, "Merge 6 pages"));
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
fn looking_inside_turns_pages_and_comes_back() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    app.get_by_label_contains("c.pdf, ").focus();
    app.run_steps(2);

    app.key_press(Key::Enter);
    app.run_steps(4);
    assert!(app.query_by_label("Page 1 of 3").is_some());

    app.key_press(Key::ArrowRight);
    app.run_steps(4);
    assert!(app.query_by_label("Page 2 of 3").is_some());

    app.get_by_label("Go to page 3").click();
    app.run_steps(4);
    assert!(app.query_by_label("Page 3 of 3").is_some());

    app.key_press(Key::Escape);
    app.run_steps(4);
    assert_eq!(cards(&app).len(), 3);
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
    assert!(app.query_by_label("Add at least two PDFs to merge.").is_some());
    assert!(app.query_by_label("Left out 1 file: only PDFs can be merged.").is_some());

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
    for label in ["Merge 60 pages", "Add PDFs", "Sort by name", "Change", "Next page", "Look inside"] {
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

    app.key_press(Key::Enter);
    app.run_steps(4);
    app.key_press(Key::Escape);
    app.run_steps(4);
    assert!(app.get_by_label_contains("a.pdf, ").is_focused(), "after looking inside");

    app.key_press(Key::Delete);
    app.run_steps(4);
    assert!(app.get_by_label_contains("b.pdf, ").is_focused(), "after removing a card");
}

#[test]
fn every_card_has_a_close_mark() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    let mark = |name: &str| format!("Remove {name} from the list");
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

    app.get_by_label_contains("c.pdf, ").focus();
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.run_steps(4);
    app.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    app.run_steps(4);
    assert!(app.query_by_label("Page 1 of 3").is_some(), "the list is out of sight");
}

#[test]
fn files_dropped_on_home_open_in_merge() {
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
    click(&mut app, "Merge 3 pages");
    // The result has to arrive even while another screen is open.
    click(&mut app, "Home");
    let row = "Open Loan papers.pdf, 2 PDFs, 3 pages, Just now";
    wait_until(&mut app, |app| has_button(app, row));
    assert_eq!(page_count(&dir.path().join("Loan papers.pdf")), 3);

    click(&mut app, "Merge PDF");
    assert!(app.query_by_label("Saved Loan papers.pdf").is_some());
    click(&mut app, "Keep editing");
    assert!(has_button(&app, "Merge 3 pages"));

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

    click(&mut app, "Merge 3 pages");
    assert!(app.query_by_label("merged.pdf is already in this folder.").is_some());
    assert_eq!(std::fs::read(&taken).unwrap(), b"mine");

    click(&mut app, "Keep both");
    wait_until(&mut app, |app| app.query_by_label("Saved merged (2).pdf").is_some());
    assert_eq!(std::fs::read(&taken).unwrap(), b"mine");
    assert_eq!(page_count(&dir.path().join("merged (2).pdf")), 3);

    click(&mut app, "Keep editing");
    click(&mut app, "Merge 3 pages");
    click(&mut app, "Replace");
    wait_until(&mut app, |app| app.query_by_label("Saved merged.pdf").is_some());
    assert_eq!(page_count(&taken), 3);
}

#[test]
fn a_failed_merge_says_why_and_can_be_tried_again() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf"]));

    type_name(&mut app, "a");
    click(&mut app, "Merge 3 pages");
    click(&mut app, "Replace");

    let reason = "a.pdf is one of the PDFs being merged. Save the result under another name.";
    wait_until(&mut app, |app| app.query_by_label(reason).is_some());
    assert_eq!(page_count(&dir.path().join("a.pdf")), 1, "the original is untouched");
    assert!(has_button(&app, "Merge 3 pages"));
}

#[test]
fn a_name_windows_cannot_use_stops_the_merge() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    type_name(&mut app, "what?");

    assert!(app.query_by_label_contains("A file name can't contain").is_some());
    assert!(app.get_by_role_and_label(Role::Button, "Merge 6 pages").accesskit_node().is_disabled());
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
fn the_preview_goes_through_every_pdf_in_order() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);
    assert!(app.query_by_label("a.pdf").is_some(), "the first PDF is selected");

    click(&mut app, "Next page");
    assert!(app.query_by_label("b.pdf").is_some() && app.query_by_label("Page 1 of 2").is_some());
    click(&mut app, "Next page");
    assert!(app.query_by_label("Page 2 of 2").is_some());
    click(&mut app, "Next page");
    assert!(app.query_by_label("c.pdf").is_some() && app.query_by_label("Page 1 of 3").is_some());
    click(&mut app, "Previous page");
    assert!(app.query_by_label("b.pdf").is_some() && app.query_by_label("Page 2 of 2").is_some());

    click(&mut app, "Look inside");
    assert!(has_button(&app, "Back") && app.query_by_label("Page 2 of 2").is_some());
}

#[test]
fn clicking_or_focusing_a_card_selects_it() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    app.get_by_label_contains("3. c.pdf, ").focus();
    app.run_steps(4);
    assert!(app.query_by_label("c.pdf").is_some(), "with the keyboard");

    // The caption, because pointing at the page itself leafs through it.
    let card = app.get_by_label_contains("2. b.pdf, ").rect();
    app.drag_at(card.center_bottom() - vec2(0.0, 6.0));
    app.drop_at(card.center_bottom() - vec2(0.0, 6.0));
    app.run_steps(4);
    assert!(app.query_by_label("b.pdf").is_some(), "with the mouse");

    app.key_press(Key::Delete);
    app.run_steps(4);
    assert!(app.query_by_label("c.pdf").is_some(), "the next one follows when it is removed");
}
