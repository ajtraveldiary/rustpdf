//! Makes the pictures for the Microsoft Store in `target/store/screenshots`, with documents that don't exist.

mod common;
#[path = "common/window.rs"]
mod window;

use std::path::{Path, PathBuf};

use common::TestPdf;
use eframe::egui::{Event, vec2};
use egui_kittest::Harness;
use lopdf::{Dictionary, Stream, dictionary};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;
use toolkit::recent::RecentFiles;
use window::{buttons, click, drop_on, wait_until};

type App = Harness<'static, ToolkitApp>;
type Color = [f32; 3];

const BLUE: Color = [0.10, 0.45, 0.91];
const GREEN: Color = [0.09, 0.50, 0.22];
const RED: Color = [0.85, 0.19, 0.15];
const GREY: Color = [0.84, 0.86, 0.88];

/// The Store wants at least 1366 x 768 pixels. This makes 1920 x 1200.
fn open() -> App {
    Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_pixels_per_point(1.5)
        .wgpu()
        .build_eframe(|cc| ToolkitApp::new(&cc.egui_ctx, RecentFiles::default()).with_updates(None))
}

fn rectangle([red, green, blue]: Color, x: f32, y: f32, width: f32, height: f32) -> String {
    format!("{red} {green} {blue} rg {x} {y} {width} {height} re f\n")
}

/// A heading, a chart and some lines of text, different on every page.
fn page(title: &str, number: usize, color: Color) -> String {
    let mut drawing = rectangle(color, 0.0, 642.0, 595.0, 200.0);
    drawing += &format!("1 1 1 rg BT /F1 40 Tf 56 672 Td ({title}) Tj ET\n");
    drawing += &format!("0.2 0.2 0.2 rg BT /F1 22 Tf 56 598 Td (Part {number}) Tj ET\n");
    let mut top = 560.0;
    if number % 2 == 1 {
        for bar in 0..6 {
            let height = 50.0 + ((bar * 37 + number * 53) % 130) as f32;
            let color = if bar % 2 == 0 { color } else { GREY };
            drawing += &rectangle(color, 62.0 + bar as f32 * 80.0, 380.0, 54.0, height);
        }
        top = 340.0;
    }
    for line in 0..((top - 70.0) / 22.0) as usize {
        if line % 6 == 5 {
            continue;
        }
        let width = if line % 6 == 4 { 260.0 } else { 440.0 + ((line * 29 + number * 17) % 44) as f32 };
        drawing += &rectangle(GREY, 56.0, top - line as f32 * 22.0, width, 8.0);
    }
    drawing
}

fn document(dir: &Path, name: &str, pages: usize, color: Color) -> PathBuf {
    let mut pdf = TestPdf::with_pages(&vec![""; pages]);
    let font = pdf.doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Bold",
    });
    for index in 0..pages {
        let drawing = page(name, index + 1, color);
        let content = pdf.doc.add_object(Stream::new(Dictionary::new(), drawing.into_bytes()));
        let page = pdf.page_mut(index);
        page.set("Contents", content);
        page.set("Resources", dictionary! { "Font" => dictionary! { "F1" => font } });
    }
    pdf.save(dir, &format!("{name}.pdf"))
}

/// Gives the page pictures, which are drawn on other threads, time to appear.
fn settle(app: &mut App) {
    wait_until(app, |app| !buttons(app).iter().any(|label| label.contains("Reading")));
    for _ in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.step();
    }
}

fn leave_out(app: &mut App, pages: &[&str]) {
    for page in pages {
        let label = buttons(app).into_iter().find(|label| label.to_lowercase().contains(page));
        click(app, &label.unwrap_or_else(|| panic!("no {page} in {:?}", buttons(app))));
    }
}

fn photograph(app: &mut App, name: &str) {
    app.event(Event::PointerGone);
    settle(app);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/store/screenshots");
    std::fs::create_dir_all(&folder).unwrap();
    app.render().unwrap().save(folder.join(format!("{name}.png"))).unwrap();
}

#[test]
#[ignore = "makes pictures for the Microsoft Store"]
fn screenshots() {
    let dir = TempDir::new().unwrap();
    // The app shows the name of the folder.
    let folder = dir.path().join("Documents");
    std::fs::create_dir(&folder).unwrap();
    let report = document(&folder, "Annual report", 8, BLUE);
    let garden = document(&folder, "Garden plan", 5, GREEN);
    let recipes = document(&folder, "Recipes", 6, RED);

    let mut app = open();
    photograph(&mut app, "1 home");

    drop_on(&mut app, &[report.clone(), garden, recipes]);
    photograph(&mut app, "2 merge");

    for (tool, name) in
        [("Organize PDF", "3 pages"), ("Compress PDF", "4 compress"), ("PDF to images", "5 images")]
    {
        let mut app = open();
        click(&mut app, tool);
        drop_on(&mut app, std::slice::from_ref(&report));
        if tool == "Organize PDF" {
            settle(&mut app);
            leave_out(&mut app, &["page 2", "page 6"]);
        }
        photograph(&mut app, name);
    }
}
