//! A screen that works on the pages of one PDF: the pages in a grid, and beside it the choices and where to
//! save.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Color32};

use super::export::compressed;
use super::files::InputFile;
use super::grid::{Action, Card, Contents, Grid, Mode};
use super::job::Work;
use super::paper::{A4_RATIO, paint_problem, paint_tile};
use super::previews::Previews;
use super::save::{Plan, SavePanel};
use super::undo::{Undo, moved};
use super::viewer::{Leaf, Viewer};
use super::{
    CARD_WIDTHS, DEFAULT_CARD_WIDTH, MARGIN, OPEN_SHORTCUT, SLIDER_NEEDS, count_text, dropped_files,
    invitation, problem_text, side_width, undo_pressed, zoom_cards,
};
use crate::drop_hint;
use crate::pdf::render::{OpenProblem, is_pdf};
use crate::pdf::{PageChoice, Turn};
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};
use crate::tools::Tool;
use crate::tools::compress_pdf::Level;

pub struct Words {
    pub name: &'static str,
    pub description: &'static str,
    pub hint: &'static str,
    /// Added to the name of the original for the name of the new file, such as " pages".
    pub suffix: &'static str,
}

/// What makes one tool for the pages of a PDF different from another.
pub trait PageTask: Default + 'static {
    const WORDS: Words;
    const ICON: &'static str;
    const COLOR: Color32;
    /// Whether all pages are picked when a PDF is opened.
    const ALL_PICKED: bool = false;

    /// What can be done with the pages.
    fn mode(&self) -> Mode;
    /// The small text under the page at a place in the grid.
    fn note(&self, _place: usize) -> String {
        String::new()
    }
    /// Another PDF was opened.
    fn opened(&mut self) {}
    /// Something was saved.
    fn saved(&mut self) {}
    /// Draws the choices the tool offers. Returns whether one was changed.
    fn options(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool;
    fn plan(&self, pages: &Pages) -> Plan;
    fn work(&self, pages: &Pages) -> Work;
    /// Like `work`, but makes a smaller file. Only used if the plan offers it.
    fn compressed_work(&self, pages: &Pages, level: Level) -> Work {
        compressed(self.work(pages), level, vec![pages.path().to_path_buf()])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageCard {
    file: Arc<InputFile>,
    choice: PageChoice,
}

impl PageCard {
    fn turned(&self, turn: impl Fn(Turn) -> Turn) -> Self {
        let choice = PageChoice { turn: turn(self.choice.turn), ..self.choice };
        Self { choice, ..self.clone() }
    }
}

impl Card for PageCard {
    type Id = usize;

    fn id(&self) -> usize {
        self.choice.page
    }

    fn name(&self) -> String {
        format!("Page {}", self.choice.page + 1)
    }

    fn file(&self) -> &InputFile {
        &self.file
    }

    fn page(&self) -> PageChoice {
        self.choice
    }

    fn is_whole_file(&self) -> bool {
        false
    }

    fn remove_label(&self) -> String {
        format!("Remove page {}", self.choice.page + 1)
    }
}

/// The user's changes to the pages, which can be undone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Arrangement {
    cards: Vec<PageCard>,
    picked: BTreeSet<usize>,
}

/// The PDF that is open.
pub struct Pages {
    file: Arc<InputFile>,
    arrangement: Undo<Arrangement>,
    /// How many pages it has, once it has been read.
    count: Option<Result<usize, OpenProblem>>,
    /// The page a click with Shift counts from.
    last_picked: Option<usize>,
}

impl Pages {
    fn new(file: InputFile) -> Self {
        Self { file: Arc::new(file), arrangement: Undo::default(), count: None, last_picked: None }
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }

    /// The number of pages in the original. Zero until it has been read.
    pub fn count(&self) -> usize {
        self.count.and_then(Result::ok).unwrap_or(0)
    }

    pub fn problem(&self) -> Option<OpenProblem> {
        self.count.and_then(Result::err)
    }

    pub fn choices(&self) -> Vec<PageChoice> {
        self.arrangement.now().cards.iter().map(|card| card.choice).collect()
    }

    /// Whether the pages are still as they are in the original.
    pub fn is_unchanged(&self) -> bool {
        let cards = &self.arrangement.now().cards;
        let as_before = |(place, card): (usize, &PageCard)| {
            card.choice == PageChoice { page: place, turn: Turn::default() }
        };
        cards.len() == self.count() && cards.iter().enumerate().all(as_before)
    }

    /// The picked pages, counting from zero.
    pub fn picked(&self) -> &BTreeSet<usize> {
        &self.arrangement.now().picked
    }

    pub fn pick(&mut self, picked: BTreeSet<usize>) {
        let cards = self.arrangement.now().cards.clone();
        self.arrangement.set(Arrangement { cards, picked });
    }

    /// Picks a page, or not if it was. With `through`, every page since the last one follows it.
    fn toggle(&mut self, page: usize, through: bool) {
        let start = self.last_picked.filter(|_| through).unwrap_or(page);
        let range: BTreeSet<usize> = (start.min(page)..=start.max(page)).collect();
        let picked = if self.picked().contains(&page) {
            self.picked().difference(&range).copied().collect()
        } else {
            self.picked().union(&range).copied().collect()
        };
        self.last_picked = Some(page);
        self.pick(picked);
    }

    fn arrange(&mut self, change: impl FnOnce(&[PageCard]) -> Vec<PageCard>) {
        let now = self.arrangement.now();
        let new = Arrangement { cards: change(&now.cards), picked: now.picked.clone() };
        self.arrangement.set(new);
    }

    fn turn(&mut self, page: usize, turn: impl Fn(Turn) -> Turn) {
        let turned = |card: &PageCard| if card.id() == page { card.turned(&turn) } else { card.clone() };
        self.arrange(|cards| cards.iter().map(turned).collect());
    }

    pub fn turn_all_right(&mut self) {
        self.arrange(|cards| cards.iter().map(|card| card.turned(Turn::right)).collect());
    }

    /// Puts every page back as it is in the original.
    pub fn start_over(&mut self) {
        let card = |page| self.card(page);
        let cards = (0..self.count()).map(card).collect();
        self.arrange(|_| cards);
    }

    fn card(&self, page: usize) -> PageCard {
        PageCard { file: self.file.clone(), choice: PageChoice { page, turn: Turn::default() } }
    }

    fn move_to(&mut self, page: usize, to: usize) {
        self.arrange(|cards| match cards.iter().position(|card| card.id() == page) {
            Some(from) => moved(cards, from, to),
            None => cards.to_vec(),
        });
    }

    fn remove(&mut self, page: usize) {
        self.arrange(|cards| cards.iter().filter(|card| card.id() != page).cloned().collect());
    }

    /// Lays out the pages as soon as it is known how many there are.
    fn read(&mut self, previews: &mut Previews, all_picked: bool) {
        if self.count.is_some() {
            return;
        }
        self.count = previews.page_count(&self.file);
        let count = self.count();
        let picked = if all_picked { (0..count).collect() } else { BTreeSet::new() };
        self.arrangement =
            Undo::new(Arrangement { cards: (0..count).map(|page| self.card(page)).collect(), picked });
    }
}

pub struct PageScreen<T> {
    task: T,
    pages: Option<Pages>,
    previews: Option<Previews>,
    grid: Grid<usize>,
    viewer: Option<Viewer>,
    save: SavePanel,
    card_width: f32,
    /// How many PDFs were opened so far, to tell their previews apart.
    opened: u64,
    /// Something to say about the files that were dropped.
    drop_problem: Option<&'static str>,
}

impl<T: PageTask> Default for PageScreen<T> {
    fn default() -> Self {
        Self {
            task: T::default(),
            pages: None,
            previews: None,
            grid: Grid::default(),
            viewer: None,
            save: SavePanel::default(),
            card_width: DEFAULT_CARD_WIDTH,
            opened: 0,
            drop_problem: None,
        }
    }
}

impl<T: PageTask> Tool for PageScreen<T> {
    fn name(&self) -> &'static str {
        T::WORDS.name
    }

    fn description(&self) -> &'static str {
        T::WORDS.description
    }

    fn icon(&self) -> &'static str {
        T::ICON
    }

    fn color(&self) -> Color32 {
        T::COLOR
    }

    fn accepts(&self, path: &Path) -> bool {
        is_pdf(path)
    }

    fn drop_text(&self, count: usize) -> String {
        match count {
            _ if self.save.is_busy() => "Wait until this is finished".to_string(),
            1 => "Drop to open it".to_string(),
            _ => "Drop one PDF at a time".to_string(),
        }
    }

    fn update(&mut self, recent: &mut RecentFiles) {
        if self.save.update(recent) {
            self.task.saved();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let previews = self.previews.get_or_insert_with(|| Previews::new(ui.ctx()));
        previews.update(ui.ctx());
        if let Some(pages) = &mut self.pages {
            pages.read(previews, T::ALL_PICKED);
        }
        if !self.save.is_busy() {
            self.accept_dropped_files(ui);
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

impl<T: PageTask> PageScreen<T> {
    fn open(&mut self, path: PathBuf) {
        self.opened += 1;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        self.save.suggest_name(format!("{name}{}", T::WORDS.suffix));
        if let Some(folder) = path.parent() {
            self.save.suggest_folder(folder);
        }
        self.save.work_changed();
        self.pages = Some(Pages::new(InputFile::alone(self.opened, path)));
        self.grid = Grid::default();
        self.viewer = None;
        self.drop_problem = None;
        self.task.opened();
    }

    fn look_inside(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(viewer), Some(previews), Some(pages)) = (&mut self.viewer, &mut self.previews, &self.pages)
        else {
            return false;
        };
        let choices = pages.choices();
        let leaves: Vec<Leaf> =
            choices.iter().map(|choice| Leaf { file: &pages.file, choice: *choice }).collect();
        if !viewer.show(ui, &leaves, previews) {
            if let Some(choice) = choices.get(viewer.page) {
                self.grid.focus(choice.page);
            }
            self.viewer = None;
            ui.ctx().request_repaint();
        }
        true
    }

    fn overview(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let frame = egui::Frame::new().fill(COLORS.surface);
        if self.pages.is_some() {
            egui::Panel::right("side")
                .exact_size(side_width(ui))
                .resizable(false)
                .frame(frame.inner_margin(20.0))
                .show(ui, |ui| self.side(ui, window));
        }
        egui::Panel::top("heading")
            .show_separator_line(false)
            .frame(frame.inner_margin(egui::Margin::symmetric(MARGIN, 18)))
            .show(ui, |ui| self.heading(ui, window));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if self.pages.is_some() {
                self.grid(ui);
            } else if invitation(ui, (T::ICON, T::COLOR), "Drop a PDF here", T::WORDS.hint, "Open PDF") {
                self.pick_file(window);
            }
        });
    }

    fn heading(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let editable = !self.save.is_busy();
        ui.horizontal(|ui| {
            ui.set_height(theme::BUTTON_HEIGHT);
            let room = ui.available_width();
            ui.heading(T::WORDS.name);
            if self.pages.is_none() {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if theme::button(ui, icon::OPEN, "Open another", editable).clicked() {
                    self.pick_file(window);
                }
                ui.add_space(8.0);
                if self.task.mode() != Mode::Look {
                    let can_undo =
                        editable && self.pages.as_ref().is_some_and(|pages| pages.arrangement.can_undo());
                    if theme::icon_button(ui, icon::UNDO, "Undo (Ctrl+Z)", can_undo).clicked() {
                        self.undo();
                    }
                }
                if room > SLIDER_NEEDS {
                    ui.add_space(8.0);
                    theme::slider(ui, &mut self.card_width, CARD_WIDTHS)
                        .on_hover_text("Page size (Ctrl+scroll)");
                }
            });
        });
        if let Some(problem) = self.drop_problem {
            ui.colored_label(COLORS.warning, problem);
        }
        if let Some(pages) = &self.pages {
            ui.horizontal(|ui| {
                ui.colored_label(COLORS.muted, count_text(pages.count));
                let name = egui::Label::new(theme::strong(pages.file.name(), 14.0)).truncate();
                ui.add(name).on_hover_text(pages.path().display().to_string());
            });
        }
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let (Some(previews), Some(pages)) = (&mut self.previews, &mut self.pages) else {
            return;
        };
        if let Some(problem) = pages.problem() {
            show_problem(ui, problem);
            return;
        }
        zoom_cards(ui, &mut self.card_width);
        let mode = self.task.mode();
        let Arrangement { cards, picked } = pages.arrangement.now();
        let contents = Contents {
            cards,
            card_width: self.card_width,
            mode,
            editable: !self.save.is_busy(),
            is_marked: &|page| mode == Mode::Pick && picked.contains(&page),
            note: &|place| self.task.note(place),
        };
        let Some(action) = self.grid.show(ui, &contents, previews) else {
            return;
        };
        match action {
            Action::Look { card, .. } => {
                let place = cards.iter().position(|page| page.id() == card).unwrap_or(0);
                self.viewer = Some(Viewer::new(pages.file.id, place));
                return;
            }
            Action::Select { card, .. } if mode == Mode::Pick => {
                pages.toggle(card, ui.input(|input| input.modifiers.shift));
            }
            Action::Move { card, to } => pages.move_to(card, to),
            Action::Remove(card) => pages.remove(card),
            Action::TurnRight(card) => pages.turn(card, Turn::right),
            Action::TurnLeft(card) => pages.turn(card, Turn::left),
            Action::Select { .. } | Action::ShowInFolder(_) | Action::Spread(_) => return,
        }
        self.save.work_changed();
        ui.ctx().request_repaint();
    }

    /// The choices on top, and saving at the bottom.
    fn side(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let Some(pages) = &mut self.pages else {
            return;
        };
        egui::Panel::bottom("save")
            .frame(egui::Frame::new().inner_margin(egui::Margin { top: 16, ..Default::default() }))
            .show(ui, |ui| {
                let plan = self.task.plan(pages);
                if let Some(order) = self.save.show(ui, window, &plan) {
                    let work = match order.level {
                        Some(level) => self.task.compressed_work(pages, level),
                        None => self.task.work(pages),
                    };
                    self.save.start(ui.ctx(), order, work);
                }
            });
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                if self.task.options(ui, pages, !self.save.is_busy()) {
                    self.save.work_changed();
                    ui.ctx().request_repaint();
                }
            });
        });
    }

    fn undo(&mut self) {
        if let Some(pages) = &mut self.pages {
            pages.arrangement.undo();
            self.save.work_changed();
        }
    }

    fn shortcuts(&mut self, ui: &egui::Ui, window: &eframe::Frame) {
        if ui.input_mut(|input| input.consume_shortcut(&OPEN_SHORTCUT)) {
            self.pick_file(window);
        }
        if self.pages.as_ref().is_some_and(|pages| pages.arrangement.can_undo()) && undo_pressed(ui) {
            self.undo();
        }
    }

    fn accept_dropped_files(&mut self, ui: &egui::Ui) {
        let dropped = dropped_files(ui);
        if dropped.is_empty() {
            return;
        }
        let count = dropped.len();
        match dropped.into_iter().find(|path| is_pdf(path)) {
            Some(path) => {
                self.open(path);
                self.drop_problem =
                    (count > 1).then_some("Opened the first PDF. This tool takes one at a time.");
            }
            None => self.drop_problem = Some("That is not a PDF."),
        }
    }

    fn pick_file(&mut self, window: &eframe::Frame) {
        let dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_parent(window);
        if let Some(path) = dialog.pick_file() {
            self.open(path);
        }
    }
}

/// What to say about a PDF that can't be opened.
pub fn opening_problem(pages: &Pages) -> Option<(Color32, String)> {
    let text = match pages.problem()? {
        OpenProblem::Locked => "This PDF needs a password. Make a copy with Remove password, then use that.",
        OpenProblem::Unreadable => "This PDF can't be opened. It may be damaged, moved or deleted.",
    };
    Some((COLORS.warning, text.to_string()))
}

/// Stands in for the pages of a PDF that can't be opened.
fn show_problem(ui: &egui::Ui, problem: OpenProblem) {
    let (icon, message) = problem_text(problem);
    let height = (ui.available_height() - 48.0).clamp(80.0, 320.0);
    let size = egui::vec2(height * A4_RATIO, height);
    let sheet = egui::Rect::from_center_size(ui.max_rect().center(), size);
    paint_tile(ui.painter(), sheet, None, (1.0, COLORS.line).into());
    paint_problem(ui.painter(), sheet, icon, message);
}
