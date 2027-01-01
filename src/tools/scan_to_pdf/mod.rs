//! Scans pages, and puts them in one PDF with pages of other PDFs.

mod assemble;
mod desk;
mod panel;
mod scanning;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Color32};
use tempfile::TempDir;

pub use self::assemble::{Assembled, Part, assemble};
use self::desk::{Desk, DeskCard};
use self::panel::ScannerPanel;
use crate::drop_hint;
use crate::folders;
use crate::pdf::render::is_pdf;
use crate::pdf::{PageChoice, Turn, check_output_is_not_an_input};
use crate::recent::RecentFiles;
use crate::scanner::{ScanError, Scanners, Whites, WindowsScanners};
use crate::screen::export::at_level;
use crate::screen::grid::{Action, Card, Contents, Grid, Mode};
use crate::screen::job::{Done, Work};
use crate::screen::previews::Previews;
use crate::screen::save::{Compressed, Plan, SavePanel};
use crate::screen::viewer::{Leaf, Viewer};
use crate::screen::{
    CARD_WIDTHS, DEFAULT_CARD_WIDTH, LABEL_NEEDS, MARGIN, OPEN_SHORTCUT, SLIDER_NEEDS, dropped_files,
    invitation, page_count_text, side_width, undo_pressed, zoom_cards,
};
use crate::theme::{self, COLORS, icon, tool_color};
use crate::tools::Tool;

const NAME: &str = "Scan to PDF";
const HINT: &str = "Click a page to leave it out, or a stack to turn it into pages. Drag to rearrange.";

pub struct ScanToPdfTool {
    scanner: ScannerPanel,
    desk: Desk,
    /// Made when the tool is first shown, because it needs the window.
    previews: Option<Previews>,
    grid: Grid<u64>,
    viewer: Option<Viewer>,
    /// The card that is seen up close, and which of its pages.
    looking_at: (u64, usize),
    save: SavePanel,
    /// Whether pages were scanned since the last time something was saved.
    has_new_scans: bool,
    card_width: f32,
    /// Added files that were left out because they are not PDFs.
    skipped: usize,
    /// Where scanned pages are until the app closes. After `save`, which may still be reading them when
    /// all this is dropped.
    scans: Option<TempDir>,
}

impl Default for ScanToPdfTool {
    fn default() -> Self {
        Self::new(Arc::new(WindowsScanners), &folders::documents(), Whites::of_this_user())
    }
}

impl Tool for ScanToPdfTool {
    fn name(&self) -> &'static str {
        NAME
    }

    fn description(&self) -> &'static str {
        "Scan, add PDFs, combine"
    }

    fn icon(&self) -> &'static str {
        icon::SCAN
    }

    fn color(&self) -> Color32 {
        tool_color::PINK
    }

    fn accepts(&self, path: &Path) -> bool {
        is_pdf(path)
    }

    fn drop_text(&self, count: usize) -> String {
        match count {
            _ if self.save.is_busy() => "Wait until this is finished".to_string(),
            1 => "Drop to add it".to_string(),
            _ => format!("Drop to add {count} files"),
        }
    }

    fn update(&mut self, recent: &mut RecentFiles) {
        if self.save.update(recent) {
            self.has_new_scans = false;
        }
        for page in self.scanner.update() {
            self.desk.add_scan(page);
            self.has_new_scans = true;
            self.save.work_changed();
        }
    }

    fn unsaved(&self) -> Option<&'static str> {
        let has_unsaved = self.scanner.is_scanning() || self.has_new_scans && self.desk.has_scans();
        has_unsaved.then_some("Your scans are not saved yet. Closing Toolkit throws them away.")
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        self.previews.get_or_insert_with(|| Previews::new(ui.ctx())).update(ui.ctx());
        if !self.save.is_busy() {
            let dropped = dropped_files(ui);
            if !dropped.is_empty() {
                self.add_files(dropped);
            }
            // Up close the desk is out of sight, so nothing should change it unseen.
            if self.viewer.is_none() {
                self.shortcuts(ui, window);
            }
        }
        if !self.look_inside(ui) {
            self.overview(ui, window);
        }
        drop_hint::paint(ui, |count| self.drop_text(count));
    }
}

impl ScanToPdfTool {
    /// New files go in `folder`, unless a PDF is added first: then they go beside it.
    pub fn new(scanners: Arc<dyn Scanners>, folder: &Path, whites: Whites) -> Self {
        let mut save = SavePanel::named("scan");
        save.suggest_folder(folder);
        Self {
            scanner: ScannerPanel::new(scanners, whites),
            desk: Desk::default(),
            previews: None,
            grid: Grid::default(),
            viewer: None,
            looking_at: (0, 0),
            save,
            has_new_scans: false,
            card_width: DEFAULT_CARD_WIDTH,
            skipped: 0,
            scans: None,
        }
    }

    /// Shows the pages up close. Returns `false` if that was not asked for.
    fn look_inside(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(viewer), Some(previews)) = (&mut self.viewer, &mut self.previews) else {
            return false;
        };
        let (cards, leaves) = leaves(self.desk.cards(), previews);
        // The number of a page changes when a stack before it has been read.
        let (looking_at, page) = self.looking_at;
        let first_of = |card| cards.iter().position(|id| *id == card);
        if let Some(first) = first_of(looking_at) {
            viewer.page = first + page;
        }
        let is_open = viewer.show(ui, &leaves, previews);
        if let Some((card, first)) = cards.get(viewer.page).and_then(|card| Some((*card, first_of(*card)?))) {
            self.looking_at = (card, viewer.page - first);
        }
        if !is_open {
            if let Some(card) = cards.get(viewer.page) {
                self.grid.focus(*card);
            }
            self.viewer = None;
            ui.ctx().request_repaint();
        }
        true
    }

    fn overview(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let frame = egui::Frame::new().fill(COLORS.surface);
        egui::Panel::right("side")
            .exact_size(side_width(ui))
            .resizable(false)
            .frame(frame.inner_margin(20.0))
            .show(ui, |ui| self.side(ui, window));
        egui::Panel::top("heading")
            .show_separator_line(false)
            .frame(frame.inner_margin(egui::Margin::symmetric(MARGIN, 18)))
            .show(ui, |ui| self.heading(ui, window));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if self.desk.cards().is_empty() {
                self.empty(ui, window);
            } else {
                self.grid(ui);
            }
        });
    }

    fn empty(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let can_scan = self.scanner.is_ready();
        let button = if can_scan { "Start scanning" } else { "Add PDFs" };
        let hint = "Pages and PDFs come together here, and you choose which go in the new PDF.";
        let look = (icon::SCAN, tool_color::PINK);
        if invitation(ui, look, "Scan pages or drop PDFs here", hint, button) {
            if can_scan { self.start_scan(ui.ctx()) } else { self.pick_files(window) }
        }
    }

    fn heading(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let editable = !self.save.is_busy();
        let has_cards = !self.desk.cards().is_empty();
        ui.horizontal(|ui| {
            ui.set_height(theme::BUTTON_HEIGHT);
            let room = ui.available_width();
            ui.heading(NAME);
            let has_room = ui.available_width() > LABEL_NEEDS;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let add = if has_room { "Add PDFs" } else { "Add" };
                // On an empty desk without a scanner, the large button does the same.
                if (has_cards || self.scanner.is_ready() || self.scanner.is_scanning())
                    && theme::button(ui, icon::ADD, add, editable).clicked()
                {
                    self.pick_files(window);
                }
                ui.add_space(8.0);
                if has_cards && theme::icon_button(ui, icon::CLEAR, "Remove everything", editable).clicked() {
                    self.change(Desk::clear);
                }
                let can_undo = editable && self.desk.can_undo();
                if (has_cards || can_undo)
                    && theme::icon_button(ui, icon::UNDO, "Undo (Ctrl+Z)", can_undo).clicked()
                {
                    self.change(Desk::undo);
                }
                if has_cards && room > SLIDER_NEEDS {
                    ui.add_space(8.0);
                    theme::slider(ui, &mut self.card_width, CARD_WIDTHS)
                        .on_hover_text("Page size (Ctrl+scroll)");
                }
            });
        });
        if has_cards {
            self.picking(ui, editable);
        }
        if self.skipped > 0 {
            let files = if self.skipped == 1 { "1 file" } else { &format!("{} files", self.skipped) };
            ui.colored_label(COLORS.warning, format!("Left out {files}: only PDFs can be added."));
        }
    }

    /// Says what clicking does, with buttons to pick everything or nothing.
    fn picking(&mut self, ui: &mut egui::Ui, editable: bool) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let wanted = self.desk.cards().iter().filter(|card| card.wanted).count();
            if theme::text_button(ui, "Pick none", editable && wanted > 0).clicked() {
                self.change(|desk| desk.want_all(false));
            }
            let has_others = wanted < self.desk.cards().len();
            if theme::text_button(ui, "Pick all", editable && has_others).clicked() {
                self.change(|desk| desk.want_all(true));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let hint = egui::RichText::new(HINT).color(COLORS.muted);
                ui.add(egui::Label::new(hint).truncate());
            });
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let Some(previews) = &mut self.previews else {
            return;
        };
        zoom_cards(ui, &mut self.card_width);
        let cards = self.desk.cards();
        let wanted = |id| cards.iter().any(|card| card.id() == id && card.wanted);
        let contents = Contents {
            cards,
            card_width: self.card_width,
            mode: Mode::PickAndArrange,
            editable: !self.save.is_busy(),
            is_marked: &wanted,
            note: &|place| cards.get(place).and_then(DeskCard::origin).unwrap_or_default(),
        };
        let Some(action) = self.grid.show(ui, &contents, previews) else {
            return;
        };
        match action {
            Action::Look { card, page } => {
                let (ids, _) = leaves(cards, previews);
                let first = ids.iter().position(|id| *id == card);
                let file = cards.iter().find(|desk_card| desk_card.id() == card);
                if let (Some(first), Some(file)) = (first, file) {
                    let page = if file.is_whole_file() { page } else { 0 };
                    self.looking_at = (card, page);
                    self.viewer = Some(Viewer::new(file.file().id, first + page));
                }
            }
            Action::Spread(id) => {
                let file = cards.iter().find(|card| card.id() == id);
                // Until it has been read, it is not known how many pages there are.
                if let Some(Ok(count)) = file.and_then(|card| previews.page_count(card.file())) {
                    self.change(|desk| desk.spread(id, count));
                }
            }
            Action::Select { card, .. } => {
                let through = ui.input(|input| input.modifiers.shift);
                self.change(|desk| desk.toggle(card, through));
            }
            Action::Move { card, to } => self.change(|desk| desk.move_to(card, to)),
            Action::Remove(card) => self.change(|desk| desk.remove(card)),
            Action::TurnRight(card) => self.change(|desk| desk.turn(card, Turn::right)),
            Action::TurnLeft(card) => self.change(|desk| desk.turn(card, Turn::left)),
            Action::ShowInFolder(path) => self.save.note_open_problem(&path, opener::reveal(&path)),
        }
        ui.ctx().request_repaint();
    }

    /// Scanning on top, and saving at the bottom once there is something to save.
    fn side(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        if !self.desk.cards().is_empty() || self.save.is_busy() {
            let plan = self.plan();
            egui::Panel::bottom("save")
                .frame(egui::Frame::new().inner_margin(egui::Margin { top: 16, ..Default::default() }))
                .show(ui, |ui| {
                    if let Some(order) = self.save.show(ui, window, &plan) {
                        let work = at_level(self.work(), order.level, self.desk.originals());
                        self.save.start(ui.ctx(), order, work);
                    }
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                if self.scanner.show(ui, !self.save.is_busy()) {
                    self.start_scan(ui.ctx());
                }
            });
        });
    }

    fn plan(&mut self) -> Plan {
        let (mut pages, mut unread, mut unopened) = (0, 0, 0);
        for card in self.desk.cards().iter().filter(|card| card.wanted) {
            if !card.is_whole_file() {
                pages += 1;
                continue;
            }
            match self.previews.as_mut().and_then(|previews| previews.page_count(card.file())) {
                Some(Ok(count)) => pages += count,
                Some(Err(_)) => unopened += 1,
                None => unread += 1,
            }
        }
        let any = pages + unread + unopened > 0;
        let is_scanning = self.scanner.is_scanning();
        let hint = match unopened {
            _ if !any => Some((COLORS.muted, "Pick at least one page.".to_string())),
            _ if is_scanning => Some((COLORS.muted, "You can export once the scan is finished.".to_string())),
            0 => None,
            1 => Some((COLORS.warning, "1 PDF can't be opened.".to_string())),
            _ => Some((COLORS.warning, format!("{unopened} PDFs can't be opened."))),
        };
        let is_counted = any && unread == 0 && unopened == 0;
        Plan {
            ending: ".pdf",
            compressed: Some(Compressed::PDF),
            action: if is_counted {
                format!("Export {}", page_count_text(pages))
            } else {
                "Export".to_string()
            },
            busy: "Making the PDF…",
            ready: any && !is_scanning,
            hint,
        }
    }

    fn work(&self) -> Work {
        let (files, parts) = self.desk.parts();
        let originals = self.desk.originals();
        Box::new(move |output, if_taken, progress| {
            check_output_is_not_an_input(&originals, output)?;
            let Assembled { page_count, warnings } = assemble(&files, &parts, output, if_taken, progress)?;
            Ok(Done { summary: page_count_text(page_count), warnings, ..Done::default() })
        })
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        match self.scans_folder() {
            Ok(folder) => self.scanner.start(ctx, &folder),
            Err(error) => self.scanner.say(ScanError::Store(error).to_string()),
        }
    }

    fn scans_folder(&mut self) -> io::Result<PathBuf> {
        let scans = match self.scans.take() {
            Some(scans) => scans,
            None => tempfile::Builder::new().prefix("toolkit scans ").tempdir()?,
        };
        Ok(self.scans.insert(scans).path().to_path_buf())
    }

    fn shortcuts(&mut self, ui: &egui::Ui, window: &eframe::Frame) {
        if ui.input_mut(|input| input.consume_shortcut(&OPEN_SHORTCUT)) {
            self.pick_files(window);
        }
        if self.desk.can_undo() && undo_pressed(ui) {
            self.change(Desk::undo);
        }
    }

    /// Changes the desk. What was said about it before no longer applies.
    fn change(&mut self, change: impl FnOnce(&mut Desk)) {
        change(&mut self.desk);
        self.save.work_changed();
        self.skipped = 0;
    }

    fn pick_files(&mut self, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().add_filter("PDFs", &["pdf"]).set_parent(window);
        if let Some(paths) = dialog.pick_files() {
            self.add_files(paths);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (pdfs, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_pdf(path));
        let first_folder = pdfs.first().and_then(|path| path.parent()).map(Path::to_path_buf);
        if let Some(folder) = first_folder.filter(|_| self.desk.cards().is_empty()) {
            self.save.suggest_folder(&folder);
        }
        self.change(|desk| desk.add_pdfs(pdfs));
        self.skipped = others.len();
    }
}

/// Every page on the desk in order, and the card that each is on. PDFs that can't be opened have none.
fn leaves<'a>(cards: &'a [DeskCard], previews: &mut Previews) -> (Vec<u64>, Vec<Leaf<'a>>) {
    let mut found = Vec::new();
    for card in cards {
        let file = card.file();
        if card.is_whole_file() {
            let count = previews.page_count(file).and_then(Result::ok).unwrap_or(0);
            let choice = |page| PageChoice { page, turn: Turn::default() };
            found.extend((0..count).map(|page| (card.id(), Leaf { file, choice: choice(page) })));
        } else {
            found.push((card.id(), Leaf { file, choice: card.page() }));
        }
    }
    found.into_iter().unzip()
}
