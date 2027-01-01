//! A desk on which whole PDFs and loose pages lie side by side: to pick, drag, turn and look at. Tools that
//! bring pages of several files together are built around it.

mod cards;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};

pub use self::cards::{Desk, DeskCard};
use super::export::at_level;
use super::files::InputFile;
use super::grid::{Action, Card, Contents, Grid, Mode};
use super::job::{Order, Work};
use super::previews::Previews;
use super::save::SavePanel;
use super::viewer::{Leaf, Viewer};
use super::{
    CARD_WIDTHS, DEFAULT_CARD_WIDTH, LABEL_NEEDS, OPEN_SHORTCUT, SLIDER_NEEDS, dropped_files, undo_pressed,
    zoom_cards,
};
use crate::pdf::render::{OpenProblem, is_pdf};
use crate::pdf::{PageChoice, Part, Turn};
use crate::scanner::ScannedPage;
use crate::theme::{self, COLORS, icon};

const HINT: &str = "Click a page to leave it out, or a stack to turn it into pages. Drag to rearrange.";

pub struct DeskView {
    desk: Desk,
    pub save: SavePanel,
    /// Made when the tool is first shown, because it needs the window.
    previews: Option<Previews>,
    grid: Grid<u64>,
    viewer: Option<Viewer>,
    /// The card that is seen up close, and which of its pages.
    looking_at: (u64, usize),
    card_width: f32,
    /// Added files that were left out because they are not PDFs.
    skipped: usize,
    /// Whether a PDF that is added to an empty desk, and is the only one, opens as its pages.
    opens_only_pdf: bool,
    /// Set from when such a PDF is added until it has been read.
    is_opening: bool,
}

/// What would go in the new PDF now.
#[derive(Debug, Default)]
pub struct Wanted {
    /// Those in PDFs that have been read.
    pages: usize,
    unread: usize,
    problems: Vec<OpenProblem>,
}

impl Wanted {
    pub fn is_empty(&self) -> bool {
        self.pages + self.unread + self.problems.len() == 0
    }

    /// The number of pages, once every PDF has been read.
    pub fn page_count(&self) -> Option<usize> {
        let is_counted = !self.is_empty() && self.unread == 0 && self.problems.is_empty();
        is_counted.then_some(self.pages)
    }

    /// Why there is nothing to make, or what will go wrong.
    pub fn hint(&self) -> Option<(Color32, String)> {
        if self.is_empty() {
            return Some((COLORS.muted, "Pick at least one page.".to_string()));
        }
        let text = match self.problems[..] {
            [] => return None,
            [OpenProblem::Locked] => {
                "1 PDF needs a password. Make a copy with Remove password, then use that.".to_string()
            }
            [OpenProblem::Unreadable] => "1 PDF can't be opened.".to_string(),
            _ => format!("{} PDFs can't be opened.", self.problems.len()),
        };
        Some((COLORS.warning, text))
    }
}

/// What the heading has besides the buttons that every desk has.
pub struct Heading {
    pub name: &'static str,
    /// Left out where a large button on the empty desk does the same.
    pub can_add: bool,
    pub can_sort: bool,
}

impl DeskView {
    pub fn new(save: SavePanel, opens_only_pdf: bool) -> Self {
        Self {
            desk: Desk::default(),
            save,
            previews: None,
            grid: Grid::default(),
            viewer: None,
            looking_at: (0, 0),
            card_width: DEFAULT_CARD_WIDTH,
            skipped: 0,
            opens_only_pdf,
            is_opening: false,
        }
    }

    pub fn desk(&self) -> &Desk {
        &self.desk
    }

    pub fn drop_text(&self, count: usize) -> String {
        match count {
            _ if self.save.is_busy() => "Wait until this is finished".to_string(),
            1 => "Drop to add it".to_string(),
            _ => format!("Drop to add {count} files"),
        }
    }

    /// Takes in files and keys, and shows a page up close if that was asked for. Returns whether the desk
    /// itself should be shown.
    pub fn begin(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) -> bool {
        self.previews.get_or_insert_with(|| Previews::new(ui.ctx())).update(ui.ctx());
        if !self.save.is_busy() {
            let dropped = dropped_files(ui);
            if !dropped.is_empty() {
                self.add_files(dropped);
            }
            self.open_only_pdf();
            // Up close the desk is out of sight, so nothing should change it unseen.
            if self.viewer.is_none() {
                self.shortcuts(ui, window);
            }
        }
        !self.look_inside(ui)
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

    pub fn heading(&mut self, ui: &mut egui::Ui, window: &eframe::Frame, heading: &Heading) {
        let editable = !self.save.is_busy();
        let has_cards = !self.desk.cards().is_empty();
        ui.horizontal(|ui| {
            ui.set_height(theme::BUTTON_HEIGHT);
            let room = ui.available_width();
            ui.heading(heading.name);
            let has_room = ui.available_width() > LABEL_NEEDS;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let add = if has_room { "Add PDFs" } else { "Add" };
                if heading.can_add && theme::button(ui, icon::ADD, add, editable).clicked() {
                    self.pick_files(window);
                }
                ui.add_space(8.0);
                if has_cards && theme::icon_button(ui, icon::CLEAR, "Remove everything", editable).clicked() {
                    self.change(Desk::clear);
                }
                if heading.can_sort && has_cards {
                    let can_sort = editable && self.desk.cards().len() > 1 && self.desk.has_only_stacks();
                    if theme::icon_button(ui, icon::SORT, "Sort by name", can_sort).clicked() {
                        self.change(Desk::sort_by_name);
                    }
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

    /// `note` gives the small text under the page at a place.
    pub fn grid(&mut self, ui: &mut egui::Ui, note: &dyn Fn(usize, &DeskCard) -> String) {
        let Some(previews) = &mut self.previews else {
            return;
        };
        zoom_cards(ui, &mut self.card_width);
        let cards = self.desk.cards();
        let wanted: HashSet<u64> = cards.iter().filter(|card| card.wanted).map(Card::id).collect();
        let contents = Contents {
            cards,
            card_width: self.card_width,
            mode: Mode::PickAndArrange,
            editable: !self.save.is_busy(),
            is_marked: &|id| wanted.contains(&id),
            note: &|place| cards.get(place).map(|card| note(place, card)).unwrap_or_default(),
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

    pub fn wanted(&mut self) -> Wanted {
        let mut wanted = Wanted::default();
        for card in self.desk.cards().iter().filter(|card| card.wanted) {
            if !card.is_whole_file() {
                wanted.pages += 1;
                continue;
            }
            match self.previews.as_mut().and_then(|previews| previews.page_count(card.file())) {
                Some(Ok(count)) => wanted.pages += count,
                Some(Err(problem)) => wanted.problems.push(problem),
                None => wanted.unread += 1,
            }
        }
        wanted
    }

    /// The files and the parts of them that go in the new PDF.
    pub fn parts(&mut self) -> (Vec<PathBuf>, Vec<Part>) {
        let count = self.count_of_only_pdf();
        let (files, parts) = self.desk.parts();
        // Saving may find more pages in a damaged PDF than were shown, and they should not get lost.
        let is_whole = self.desk.is_one_untouched_pdf(count);
        (files, if is_whole { vec![Part::Whole { file: 0 }] } else { parts })
    }

    /// How many pages the PDF has, once it has been read.
    fn count_of(&mut self, file: &InputFile) -> Option<Result<usize, OpenProblem>> {
        self.previews.as_mut()?.page_count(file)
    }

    /// How many pages the only PDF on the desk has in the original, once it has been read.
    pub fn count_of_only_pdf(&mut self) -> Option<usize> {
        let file = self.desk.only_file()?.clone();
        self.count_of(&file)?.ok()
    }

    /// For each card, how many wanted pages come before it. Ends where a PDF has not been read yet.
    pub fn pages_before(&mut self) -> Vec<usize> {
        let (mut before, mut pages) = (Vec::new(), 0);
        for card in self.desk.cards() {
            before.push(pages);
            if !card.wanted {
                continue;
            }
            if !card.is_whole_file() {
                pages += 1;
                continue;
            }
            match self.previews.as_mut().and_then(|previews| previews.page_count(card.file())) {
                Some(Ok(count)) => pages += count,
                _ => break,
            }
        }
        before
    }

    pub fn start(&mut self, ctx: &egui::Context, order: Order, work: Work) {
        let work = at_level(work, order.level, self.desk.originals());
        self.save.start(ctx, order, work);
    }

    fn shortcuts(&mut self, ui: &egui::Ui, window: &eframe::Frame) {
        if ui.input_mut(|input| input.consume_shortcut(&OPEN_SHORTCUT)) {
            self.pick_files(window);
        }
        if self.desk.can_undo() && undo_pressed(ui) {
            self.change(Desk::undo);
        }
    }

    pub fn add_scan(&mut self, page: ScannedPage) {
        self.desk.add_scan(page);
        self.save.work_changed();
    }

    /// Changes the desk. What was said about it before no longer applies.
    pub fn change(&mut self, change: impl FnOnce(&mut Desk)) {
        change(&mut self.desk);
        self.save.work_changed();
        self.skipped = 0;
    }

    pub fn pick_files(&mut self, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().add_filter("PDFs", &["pdf"]).set_parent(window);
        if let Some(paths) = dialog.pick_files() {
            self.add_files(paths);
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (pdfs, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_pdf(path));
        let was_empty = self.desk.cards().is_empty();
        let first_folder = pdfs.first().and_then(|path| path.parent()).map(Path::to_path_buf);
        if let Some(folder) = first_folder.filter(|_| was_empty) {
            self.save.suggest_folder(&folder);
            self.save.forget_typed_name();
        }
        if self.opens_only_pdf {
            if !pdfs.is_empty() {
                self.is_opening = was_empty && pdfs.len() == 1;
            }
            let page_count = self.count_of_only_pdf();
            self.change(|desk| desk.add_pdfs_beside(pdfs, page_count));
        } else {
            self.change(|desk| desk.add_pdfs(pdfs));
        }
        self.skipped = others.len();
    }

    fn open_only_pdf(&mut self) {
        if !self.is_opening {
            return;
        }
        let Some(file) = self.desk.only_file().cloned() else {
            self.is_opening = false;
            return;
        };
        if let Some(count) = self.count_of(&file) {
            self.is_opening = false;
            // The user may have done something with it in the meantime.
            if let (Ok(count), true) = (count, self.desk.is_one_untouched_pdf(None)) {
                self.desk.open_only_pdf(count);
            }
        }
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
