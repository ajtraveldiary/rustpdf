//! What the screens of the tools are made of. A tool that makes one PDF of whole files uses [`join`], one that
//! works on a single PDF uses [`pages`], and one that brings pages of several together uses [`desk`].

mod cells;
pub mod desk;
pub mod export;
pub mod files;
pub mod grid;
pub mod job;
pub mod join;
pub mod pages;
mod paper;
pub mod picker;
mod preview;
pub mod previews;
pub mod save;
pub mod undo;
pub mod viewer;

use std::ops::RangeInclusive;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers};

use crate::pdf::render::OpenProblem;
use crate::theme::{self, icon};

pub const CARD_WIDTHS: RangeInclusive<f32> = 120.0..=320.0;
pub const DEFAULT_CARD_WIDTH: f32 = 150.0;
pub const MARGIN: i8 = 24;
const SIDE_WIDTH: f32 = 320.0;
const NARROW_SIDE_WIDTH: f32 = 272.0;
/// Below this width the side panel gets narrower, to leave room for the grid.
const NARROW_SCREEN: f32 = 860.0;
/// The slider is left out when the heading has less room than this. Ctrl+scroll still works.
pub const SLIDER_NEEDS: f32 = 560.0;
/// With less room than this beside the title, the button there gets a shorter label.
pub const LABEL_NEEDS: f32 = 230.0;
pub const OPEN_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const UNDO_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);

pub fn page_count_text(count: usize) -> String {
    if count == 1 { "1 page".to_string() } else { format!("{count} pages") }
}

fn count_text(count: Option<Result<usize, OpenProblem>>) -> String {
    match count {
        None => "Reading…".to_string(),
        Some(Ok(count)) => page_count_text(count),
        Some(Err(OpenProblem::Locked)) => "Locked".to_string(),
        Some(Err(OpenProblem::Unreadable)) => "Damaged or missing".to_string(),
    }
}

/// The icon and words for a file without pages to show.
fn problem_text(problem: OpenProblem) -> (&'static str, &'static str) {
    match problem {
        OpenProblem::Locked => (icon::LOCK, "Needs a password"),
        OpenProblem::Unreadable => (icon::WARNING, "Can't be opened"),
    }
}

pub fn side_width(ui: &egui::Ui) -> f32 {
    if ui.available_width() < NARROW_SCREEN { NARROW_SIDE_WIDTH } else { SIDE_WIDTH }
}

/// Fills an empty screen. Returns whether its button was clicked.
pub fn invitation(
    ui: &mut egui::Ui,
    (icon, color): (&str, Color32),
    title: &str,
    hint: &str,
    button: &str,
) -> bool {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.5 - 150.0).max(16.0));
        ui.label(egui::RichText::new(icon).font(theme::icons(56.0)).color(color));
        ui.add_space(16.0);
        ui.label(egui::RichText::new(title).size(22.0));
        ui.weak(hint);
        ui.add_space(16.0);
        theme::primary_button(ui, button, 0.0, true).clicked()
    })
    .inner
}

/// Ctrl+scroll over the grid makes its cards larger or smaller.
pub fn zoom_cards(ui: &egui::Ui, card_width: &mut f32) {
    if ui.rect_contains_pointer(ui.max_rect()) {
        let zoom = ui.input(|input| input.zoom_delta());
        *card_width = (*card_width * zoom).clamp(*CARD_WIDTHS.start(), *CARD_WIDTHS.end());
    }
}

/// Whether Ctrl+Z was pressed for the screen, and not for a text being typed.
pub fn undo_pressed(ui: &egui::Ui) -> bool {
    let elsewhere = ui.input(|input| input.modifiers.shift) || ui.ctx().text_edit_focused();
    !elsewhere && ui.input_mut(|input| input.consume_shortcut(&UNDO_SHORTCUT))
}

pub fn dropped_files(ui: &egui::Ui) -> Vec<PathBuf> {
    ui.input(|input| input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect())
}
