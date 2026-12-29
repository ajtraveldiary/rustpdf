//! Drives the whole window the way a person would, without opening one.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TestPdf;
use eframe::egui::accesskit::Role;
use eframe::egui::{DroppedFile, Key, Modifiers, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;

const PATIENCE: Duration = Duration::from_secs(20);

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
    Harness::builder().with_size(vec2(1080.0, 720.0)).build_eframe(|cc| ToolkitApp::new(&cc.egui_ctx))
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
    let start = app.get_by_label_contains(from).rect().center();
    let end = app.get_by_label_contains(to).rect().center();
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
    let end = app.get_by_label_contains(at).rect().center();
    app.drop_at(end);
    app.run_steps(8);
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
    assert!(app.query_by_label("Drop PDFs here").is_some());

    drop_files(&mut app, &sample_pdfs(&dir, &["a.pdf", "b.pdf", "c.pdf"]));

    assert_eq!(cards(&app), ["1. a.pdf, 1 page", "2. b.pdf, 2 pages", "3. c.pdf, 3 pages"]);
    assert!(app.query_by_label("3 PDFs, 6 pages").is_some());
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
    app.get_by_label_contains("a.pdf").focus();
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
    app.get_by_label_contains("c.pdf").focus();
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
    assert!(app.query_by_label("Left out 1 file: only PDFs can be merged.").is_some());

    drop_files(&mut app, &[broken]);
    assert!(app.query_by_label("2 PDFs, 2 can't be opened").is_some());
}

#[test]
fn a_long_list_fits_in_a_small_window() {
    let dir = TempDir::new().unwrap();
    let mut app = open_app();
    app.set_size(Vec2::new(640.0, 460.0));
    let one = sample_pdfs(&dir, &["a.pdf"]);

    drop_files(&mut app, &vec![one[0].clone(); 60]);

    assert_eq!(cards(&app).len(), 60);
    let merge = app.get_by_label("Merge PDFs").rect();
    assert!(merge.bottom() <= 460.0 && merge.right() <= 640.0, "Merge PDFs is off screen: {merge:?}");
}

#[test]
fn the_keyboard_keeps_its_place() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    app.key_press(Key::ArrowRight);
    app.run_steps(4);
    assert!(
        app.get_by_label_contains("a.pdf").is_focused(),
        "the first arrow press starts at the first card"
    );

    app.key_press(Key::Enter);
    app.run_steps(4);
    app.key_press(Key::Escape);
    app.run_steps(4);
    assert!(app.get_by_label_contains("a.pdf").is_focused(), "after looking inside");

    app.key_press(Key::Delete);
    app.run_steps(4);
    assert!(app.get_by_label_contains("b.pdf").is_focused(), "after removing a card");
}

#[test]
fn undo_leaves_the_list_alone_when_it_should() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with_three_pdfs(&dir);

    app.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    app.run_steps(4);
    assert_eq!(cards(&app).len(), 3, "Ctrl+Shift+Z means redo elsewhere");

    app.get_by_label_contains("c.pdf").focus();
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.run_steps(4);
    app.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    app.run_steps(4);
    assert!(app.query_by_label("Page 1 of 3").is_some(), "the list is out of sight");
}
