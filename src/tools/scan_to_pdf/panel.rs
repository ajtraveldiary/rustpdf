//! Choosing a scanner and how to scan, and the button that starts it.

use std::path::Path;
use std::sync::Arc;

use eframe::egui;

use super::scanning::{Answer, ScanJob, Storage};
use crate::scanner::{
    Abilities, ColorMode, PaperSize, PaperSource, ScanError, ScannedPage, Scanner, Scanners, Settings,
};
use crate::theme::{self, COLORS, icon};

const ROW_GAP: f32 = 10.0;

pub struct ScannerPanel {
    scanners: Arc<dyn Scanners>,
    list: Answer<Vec<Scanner>>,
    /// The id of the one that is used.
    chosen: String,
    abilities: Answer<Abilities>,
    settings: Settings,
    running: Option<ScanJob>,
    /// Scans started so far, to keep their files apart.
    started: usize,
    /// Pages scanned so far, to number them.
    scanned: usize,
    problem: Option<String>,
}

impl ScannerPanel {
    pub fn new(scanners: Arc<dyn Scanners>) -> Self {
        Self {
            scanners,
            list: Answer::default(),
            chosen: String::new(),
            abilities: Answer::default(),
            settings: Settings::default(),
            running: None,
            started: 0,
            scanned: 0,
            problem: None,
        }
    }

    pub fn is_scanning(&self) -> bool {
        self.running.is_some()
    }

    pub fn is_ready(&self) -> bool {
        self.running.is_none() && self.scanner().is_some() && self.abilities.known().is_some()
    }

    /// Takes in answers. Returns the pages that have come in.
    pub fn update(&mut self) -> Vec<ScannedPage> {
        if self.abilities.update()
            && let Some(abilities) = self.abilities.known()
        {
            self.settings = self.settings.fitted(abilities);
        }
        let Some(news) = self.running.as_ref().map(ScanJob::news) else {
            return Vec::new();
        };
        self.scanned += news.pages.len();
        if let Some(result) = news.finished {
            self.running = None;
            self.problem = result.err();
        } else if self.running.as_ref().is_some_and(ScanJob::is_stuck) {
            self.running = None;
            self.problem = Some(ScanError::Offline.to_string());
        }
        news.pages
    }

    /// Starts a scan that keeps its pages in `folder`.
    pub fn start(&mut self, ctx: &egui::Context, folder: &Path) {
        let Some(scanner) = self.scanner().filter(|_| self.is_ready()).cloned() else {
            return;
        };
        self.problem = None;
        self.started += 1;
        let storage =
            Storage { folder: folder.join(self.started.to_string()), first_number: self.scanned + 1 };
        self.running = Some(ScanJob::start(ctx, self.scanners.clone(), scanner, self.settings, storage));
    }

    pub fn say(&mut self, problem: String) {
        self.problem = Some(problem);
    }

    /// Returns whether to start a scan.
    pub fn show(&mut self, ui: &mut egui::Ui, enabled: bool) -> bool {
        self.keep_asking(ui.ctx());
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        let can_change = enabled && self.running.is_none();
        self.scanner_row(ui, can_change);
        if self.scanner().is_some() {
            self.settings(ui, can_change);
        }
        let has_scanner = self.scanner().is_some();
        let start = match &mut self.running {
            Some(job) => {
                progress(ui, job, self.scanned + 1);
                false
            }
            None if has_scanner => {
                let ready = can_change && self.is_ready();
                let button = egui::vec2(ui.available_width(), theme::BUTTON_HEIGHT);
                let centered = egui::Layout::top_down_justified(egui::Align::Center);
                ui.allocate_ui_with_layout(button, centered, |ui| {
                    theme::button(ui, icon::SCAN, "Scan", ready).clicked()
                })
                .inner
            }
            None => false,
        };
        if let Some(problem) = &self.problem {
            ui.colored_label(COLORS.danger, problem);
        }
        start
    }

    /// Looks for scanners once, and asks the chosen one what it can do.
    fn keep_asking(&mut self, ctx: &egui::Context) {
        if matches!(self.list, Answer::NotAsked) {
            let scanners = self.scanners.clone();
            self.list = Answer::ask(ctx, move || scanners.list());
        }
        if self.list.update()
            && let Some(list) = self.list.known()
        {
            let is_there = list.iter().any(|scanner| scanner.id == self.chosen);
            if !is_there {
                self.chosen = list.first().map(|scanner| scanner.id.clone()).unwrap_or_default();
            }
            self.abilities = Answer::NotAsked;
        }
        if matches!(self.abilities, Answer::NotAsked)
            && let Some(scanner) = self.scanner().cloned()
        {
            let scanners = self.scanners.clone();
            self.abilities = Answer::ask(ctx, move || scanners.abilities(&scanner));
        }
    }

    fn scanner(&self) -> Option<&Scanner> {
        self.list.known()?.iter().find(|scanner| scanner.id == self.chosen)
    }

    fn scanner_row(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let look_again = match &self.list {
            Answer::NotAsked | Answer::Waiting(_) => {
                waiting(ui, "Looking for scanners…");
                false
            }
            Answer::Failed(problem) => {
                ui.colored_label(COLORS.danger, problem);
                theme::button(ui, icon::REFRESH, "Look again", enabled).clicked()
            }
            Answer::Known(list) if list.is_empty() => {
                ui.label(theme::strong("No scanner found", 14.0));
                ui.colored_label(
                    COLORS.muted,
                    "Check that it is on, and connected to this PC or its network.",
                );
                theme::button(ui, icon::REFRESH, "Look again", enabled).clicked()
            }
            Answer::Known(list) => {
                let names: Vec<(String, String)> =
                    list.iter().map(|scanner| (scanner.id.clone(), scanner.name.clone())).collect();
                if theme::dropdown(ui, "Scanner", &mut self.chosen, &names, enabled) {
                    self.abilities = Answer::NotAsked;
                    self.problem = None;
                }
                false
            }
        };
        if look_again {
            self.look_again();
        }
    }

    fn look_again(&mut self) {
        self.list = Answer::NotAsked;
        self.abilities = Answer::NotAsked;
        self.problem = None;
    }

    fn settings(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let abilities = match &self.abilities {
            Answer::Known(abilities) => abilities,
            Answer::NotAsked | Answer::Waiting(_) => return waiting(ui, "Connecting…"),
            Answer::Failed(problem) => {
                ui.colored_label(COLORS.danger, problem);
                if theme::button(ui, icon::REFRESH, "Look again", enabled).clicked() {
                    self.look_again();
                }
                return;
            }
        };
        let sources: Vec<_> =
            abilities.trays.iter().map(|tray| (tray.source, source_name(tray.source).to_string())).collect();
        let Some(tray) = abilities.tray(self.settings.source) else {
            return;
        };
        let sizes: Vec<_> = tray.sizes().map(|size| (size, size_name(size).to_string())).collect();
        let colors: Vec<_> =
            tray.colors.iter().map(|color| (*color, color_name(*color).to_string())).collect();
        let resolutions: Vec<_> =
            tray.resolutions.iter().map(|dots| (*dots, format!("{dots} dpi"))).collect();
        let settings = &mut self.settings;
        let mut changed = false;
        ui.columns_const(|[left, right]| {
            left.spacing_mut().item_spacing.y = ROW_GAP;
            right.spacing_mut().item_spacing.y = ROW_GAP;
            changed |= theme::dropdown(left, "Paper from", &mut settings.source, &sources, enabled);
            changed |= theme::dropdown(right, "Page size", &mut settings.size, &sizes, enabled);
            changed |= theme::dropdown(left, "Colour", &mut settings.color, &colors, enabled);
            changed |=
                theme::dropdown(right, "Resolution", &mut settings.dots_per_inch, &resolutions, enabled);
        });
        if changed {
            // The glass and the feeder may not be able to do the same.
            self.settings = self.settings.fitted(abilities);
            self.problem = None;
        }
    }
}

fn progress(ui: &mut egui::Ui, job: &mut ScanJob, page: usize) {
    if job.is_stopping() {
        return waiting(ui, "Stopping…");
    }
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(format!("Scanning page {page}…"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::text_button(ui, "Stop scanning", true).clicked() {
                job.stop();
            }
        });
    });
}

fn waiting(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.colored_label(COLORS.muted, text);
    });
}

fn source_name(source: PaperSource) -> &'static str {
    match source {
        PaperSource::Glass => "Glass",
        PaperSource::Feeder => "Feeder",
        PaperSource::FeederBothSides => "Feeder, 2 sides",
    }
}

fn size_name(size: PaperSize) -> &'static str {
    match size {
        PaperSize::A4 => "A4",
        PaperSize::A5 => "A5",
        PaperSize::Letter => "Letter",
        PaperSize::Legal => "Legal",
        PaperSize::Largest => "Largest",
    }
}

fn color_name(color: ColorMode) -> &'static str {
    match color {
        ColorMode::Color => "Colour",
        ColorMode::Gray => "Greyscale",
        ColorMode::BlackAndWhite => "Black & white",
    }
}
