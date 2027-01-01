//! What lies on the desk: scanned pages, whole PDFs as stacks, and pages of stacks that were taken apart.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use crate::pdf::{PageChoice, Part, Turn};
use crate::scanner::ScannedPage;
use crate::screen::files::{FileId, InputFile, compare_names};
use crate::screen::grid::Card;
use crate::screen::undo::{Undo, moved};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    Stack,
    PdfPage(PageChoice),
    Scan { page: ScannedPage, turn: Turn },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskCard {
    id: u64,
    file: Arc<InputFile>,
    content: Content,
    /// Whether it goes in the new PDF.
    pub wanted: bool,
}

impl DeskCard {
    /// The PDF that a page was taken out of.
    pub fn origin(&self) -> Option<String> {
        matches!(self.content, Content::PdfPage(_)).then(|| self.file.name())
    }

    /// The page of a PDF that it is, if it is one.
    fn pdf_page(&self) -> Option<PageChoice> {
        match self.content {
            Content::PdfPage(choice) => Some(choice),
            _ => None,
        }
    }

    fn turned(&self, turn: impl Fn(Turn) -> Turn) -> Self {
        let content = match &self.content {
            Content::Stack => Content::Stack,
            Content::PdfPage(choice) => Content::PdfPage(PageChoice { turn: turn(choice.turn), ..*choice }),
            Content::Scan { page, turn: before } => Content::Scan { page: page.clone(), turn: turn(*before) },
        };
        Self { content, ..self.clone() }
    }
}

impl Card for DeskCard {
    type Id = u64;

    fn id(&self) -> u64 {
        self.id
    }

    fn name(&self) -> String {
        match &self.content {
            Content::Stack => self.file.name(),
            Content::PdfPage(choice) => format!("Page {}", choice.page + 1),
            Content::Scan { page, .. } => {
                page.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
            }
        }
    }

    fn file(&self) -> &InputFile {
        &self.file
    }

    fn page(&self) -> PageChoice {
        match self.content {
            Content::Stack => PageChoice { page: 0, turn: Turn::default() },
            Content::PdfPage(choice) => choice,
            Content::Scan { turn, .. } => PageChoice { page: 0, turn },
        }
    }

    fn is_whole_file(&self) -> bool {
        self.content == Content::Stack
    }

    fn remove_label(&self) -> String {
        match self.origin() {
            Some(file) => format!("Remove {} of {file}", self.name().to_lowercase()),
            None => format!("Remove {}", self.name()),
        }
    }
}

#[derive(Default)]
pub struct Desk {
    cards: Undo<Vec<DeskCard>>,
    next_id: u64,
    /// The page a click with Shift counts from.
    last_picked: Option<u64>,
}

impl Desk {
    pub fn cards(&self) -> &[DeskCard] {
        self.cards.now()
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Adds each PDF as a stack.
    pub fn add_pdfs(&mut self, paths: Vec<PathBuf>) {
        let cards = self.cards().to_vec();
        self.add_pdfs_to(cards, paths);
    }

    /// Like `add_pdfs`, but if the only PDF lies there as it was opened, it becomes a stack first. Its pages
    /// would only push the new ones away.
    pub fn add_pdfs_beside(&mut self, paths: Vec<PathBuf>, page_count: Option<usize>) {
        if self.is_one_untouched_pdf(page_count) && !paths.is_empty() {
            let stack = self.fresh(None);
            self.add_pdfs_to(stack, paths);
        } else {
            self.add_pdfs(paths);
        }
    }

    fn add_pdfs_to(&mut self, mut cards: Vec<DeskCard>, paths: Vec<PathBuf>) {
        for path in paths {
            let id = self.new_id();
            cards.push(self.stack(Arc::new(InputFile::alone(id, path))));
        }
        self.cards.set(cards);
    }

    fn stack(&mut self, file: Arc<InputFile>) -> DeskCard {
        DeskCard { id: self.new_id(), file, content: Content::Stack, wanted: true }
    }

    fn pages(&mut self, file: &Arc<InputFile>, page_count: usize) -> Vec<DeskCard> {
        let page = |page| DeskCard {
            id: self.new_id(),
            file: file.clone(),
            content: Content::PdfPage(PageChoice { page, turn: Turn::default() }),
            wanted: true,
        };
        (0..page_count).map(page).collect()
    }

    /// Adds a page that was just scanned. Undo leaves it alone, because it could only be brought back by
    /// scanning it again.
    pub fn add_scan(&mut self, page: ScannedPage) {
        let id = self.new_id();
        let file = Arc::new(InputFile::alone(id, page.path.clone()));
        let content = Content::Scan { page, turn: Turn::default() };
        let card = DeskCard { id, file, content, wanted: true };
        self.cards.change_all(|cards| cards.iter().cloned().chain([card.clone()]).collect());
    }

    /// Turns a stack into its pages, which take its place.
    pub fn spread(&mut self, id: u64, page_count: usize) {
        let Some(place) = self.place(id).filter(|place| self.cards()[*place].is_whole_file()) else {
            return;
        };
        let stack = self.cards()[place].clone();
        let pages = self.pages(&stack.file, page_count);
        let pages = pages.into_iter().map(|page| DeskCard { wanted: stack.wanted, ..page });
        let mut cards = self.cards().to_vec();
        cards.splice(place..=place, pages);
        self.cards.set(cards);
    }

    /// Every PDF that is on the desk or has a page there, in the order they were added.
    pub fn files(&self) -> Vec<Arc<InputFile>> {
        let pdfs = self.cards().iter().filter(|card| !matches!(card.content, Content::Scan { .. }));
        let files: BTreeMap<FileId, &Arc<InputFile>> = pdfs.map(|card| (card.file.id, &card.file)).collect();
        files.into_values().cloned().collect()
    }

    /// The PDF, if there is nothing else on the desk than that one or pages of it.
    pub fn only_file(&self) -> Option<&Arc<InputFile>> {
        let first = self.cards().first()?;
        let is_alone = !self.has_scans() && self.cards().iter().all(|card| card.file.id == first.file.id);
        is_alone.then_some(&first.file)
    }

    /// How the PDFs lie there when they have just been added: one as its pages, if it is known how many it
    /// has, and several as stacks.
    fn fresh(&mut self, page_count: Option<usize>) -> Vec<DeskCard> {
        let files = self.files();
        match (&files[..], page_count) {
            ([file], Some(count)) => self.pages(file, count),
            _ => files.into_iter().map(|file| self.stack(file)).collect(),
        }
    }

    /// Lays out the pages of the only PDF. That belongs to adding it, so it is not a step to undo.
    pub fn open_only_pdf(&mut self, page_count: usize) {
        let pages = self.fresh(Some(page_count));
        self.cards.replace(pages);
    }

    /// Puts back every PDF as it was when it was added. Not for a desk with scans, which would be lost.
    pub fn start_over(&mut self, page_count: Option<usize>) {
        let cards = self.fresh(page_count);
        self.cards.set(cards);
    }

    /// Whether starting over would change nothing. `page_count` is that of the only PDF.
    pub fn is_fresh(&self, page_count: Option<usize>) -> bool {
        if self.only_file().is_some() {
            let is_open = page_count.is_none() || !self.cards()[0].is_whole_file();
            return is_open && self.is_one_untouched_pdf(page_count);
        }
        let stacks = self.cards().iter().all(|card| card.wanted && card.is_whole_file());
        stacks && self.cards().is_sorted_by_key(|card| card.file.id)
    }

    /// Whether the new PDF would only be a copy of one that exists.
    pub fn is_one_untouched_pdf(&self, page_count: Option<usize>) -> bool {
        let as_before = |(page, card): (usize, &DeskCard)| {
            card.wanted && card.pdf_page() == Some(PageChoice { page, turn: Turn::default() })
        };
        self.only_file().is_some()
            && match self.cards() {
                [stack] if stack.is_whole_file() => stack.wanted,
                cards => Some(cards.len()) == page_count && cards.iter().enumerate().all(as_before),
            }
    }

    /// Whether there are only stacks, which have names to sort by.
    pub fn has_only_stacks(&self) -> bool {
        self.cards().iter().all(DeskCard::is_whole_file)
    }

    pub fn sort_by_name(&mut self) {
        let mut cards = self.cards().to_vec();
        cards.sort_by(|a, b| compare_names(&a.name(), &b.name()));
        self.cards.set(cards);
    }

    /// The pages of the only PDF that are on the desk, and those of them that go in the new one. Nothing if
    /// it is a stack, or if there is more on the desk.
    pub fn pages_of_only_pdf(&self) -> Option<(BTreeSet<usize>, BTreeSet<usize>)> {
        self.only_file()?;
        let on_desk: Option<BTreeSet<usize>> =
            self.cards().iter().map(|card| Some(card.pdf_page()?.page)).collect();
        let wanted = self.cards().iter().filter(|card| card.wanted);
        Some((on_desk?, wanted.filter_map(|card| Some(card.pdf_page()?.page)).collect()))
    }

    /// Picks these pages of the only PDF, and no others.
    pub fn want_pages(&mut self, pages: &BTreeSet<usize>) {
        let cards = self.cards().iter().map(|card| {
            let wanted = card.pdf_page().is_some_and(|choice| pages.contains(&choice.page));
            DeskCard { wanted, ..card.clone() }
        });
        self.cards.set(cards.collect());
    }

    /// Turns every page that goes in the new PDF. Stacks can't be turned.
    pub fn turn_all_right(&mut self) {
        let turned = |card: &DeskCard| if card.wanted { card.turned(Turn::right) } else { card.clone() };
        self.cards.set(self.cards().iter().map(turned).collect());
    }

    /// Picks a card, or not if it was. With `through`, every card since the last one follows it.
    pub fn toggle(&mut self, id: u64, through: bool) {
        let Some(place) = self.place(id) else {
            return;
        };
        let start = self.last_picked.filter(|_| through).and_then(|id| self.place(id)).unwrap_or(place);
        let range = start.min(place)..=start.max(place);
        let wanted = !self.cards()[place].wanted;
        self.last_picked = Some(id);
        self.want(wanted, |place| range.contains(&place));
    }

    pub fn want_all(&mut self, wanted: bool) {
        self.want(wanted, |_| true);
    }

    fn want(&mut self, wanted: bool, which: impl Fn(usize) -> bool) {
        let cards = self.cards().iter().enumerate().map(|(place, card)| {
            let wanted = if which(place) { wanted } else { card.wanted };
            DeskCard { wanted, ..card.clone() }
        });
        self.cards.set(cards.collect());
    }

    pub fn turn(&mut self, id: u64, turn: impl Fn(Turn) -> Turn) {
        let turned = |card: &DeskCard| if card.id == id { card.turned(&turn) } else { card.clone() };
        self.cards.set(self.cards().iter().map(turned).collect());
    }

    pub fn move_to(&mut self, id: u64, to: usize) {
        if let Some(from) = self.place(id) {
            self.cards.set(moved(self.cards(), from, to));
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.cards.set(self.cards().iter().filter(|card| card.id != id).cloned().collect());
    }

    pub fn clear(&mut self) {
        self.cards.set(Vec::new());
    }

    pub fn can_undo(&self) -> bool {
        self.cards.can_undo()
    }

    pub fn undo(&mut self) {
        self.cards.undo();
    }

    fn place(&self, id: u64) -> Option<usize> {
        self.cards().iter().position(|card| card.id == id)
    }

    pub fn has_scans(&self) -> bool {
        self.cards().iter().any(|card| matches!(card.content, Content::Scan { .. }))
    }

    /// Every PDF on the desk, also those that are left out.
    pub fn originals(&self) -> Vec<PathBuf> {
        self.files().iter().map(|file| file.path.clone()).collect()
    }

    /// The files and parts that make the new PDF.
    pub fn parts(&self) -> (Vec<PathBuf>, Vec<Part>) {
        let mut files: Vec<&Arc<InputFile>> = Vec::new();
        let mut parts = Vec::new();
        for card in self.cards().iter().filter(|card| card.wanted) {
            if let Content::Scan { page, turn } = &card.content {
                parts.push(Part::Scan { page: page.clone(), turn: *turn });
                continue;
            }
            // The same PDF added twice is two files here, so that no page is used twice.
            let known = files.iter().position(|file| file.id == card.file.id);
            let file = known.unwrap_or(files.len());
            if known.is_none() {
                files.push(&card.file);
            }
            parts.push(match &card.content {
                Content::PdfPage(choice) => Part::Page { file, choice: *choice },
                _ => Part::Whole { file },
            });
        }
        (files.into_iter().map(|file| file.path.clone()).collect(), parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::ColorMode;

    fn scan(number: usize) -> ScannedPage {
        let path = PathBuf::from(format!("Scan {number}.jpg"));
        ScannedPage { path, width: 10, height: 20, dots_per_inch: 100, color: ColorMode::Gray }
    }

    fn desk() -> Desk {
        let mut desk = Desk::default();
        desk.add_scan(scan(1));
        desk.add_pdfs(vec!["report.pdf".into()]);
        desk.add_scan(scan(2));
        desk
    }

    fn names(desk: &Desk) -> Vec<String> {
        desk.cards().iter().map(Card::name).collect()
    }

    fn id(desk: &Desk, name: &str) -> u64 {
        desk.cards().iter().find(|card| card.name() == name).unwrap().id
    }

    #[test]
    fn a_stack_turns_into_pages_where_it_lies() {
        let mut desk = desk();
        assert_eq!(names(&desk), ["Scan 1", "report.pdf", "Scan 2"]);

        desk.spread(id(&desk, "report.pdf"), 2);
        assert_eq!(names(&desk), ["Scan 1", "Page 1", "Page 2", "Scan 2"]);

        desk.undo();
        assert_eq!(names(&desk), ["Scan 1", "report.pdf", "Scan 2"]);
    }

    #[test]
    fn only_what_is_wanted_goes_in_the_pdf_in_the_order_of_the_desk() {
        let mut desk = desk();
        desk.spread(id(&desk, "report.pdf"), 3);
        desk.toggle(id(&desk, "Page 2"), false);
        desk.move_to(id(&desk, "Page 3"), 0);
        desk.turn(id(&desk, "Page 3"), Turn::right);
        desk.add_pdfs(vec!["report.pdf".into()]);

        let (files, parts) = desk.parts();

        assert_eq!(files, [PathBuf::from("report.pdf"), PathBuf::from("report.pdf")]);
        let page = |page, turn| Part::Page { file: 0, choice: PageChoice { page, turn } };
        let scanned = |number| Part::Scan { page: scan(number), turn: Turn::default() };
        let expected = [
            page(2, Turn::default().right()),
            scanned(1),
            page(0, Turn::default()),
            scanned(2),
            Part::Whole { file: 1 },
        ];
        assert_eq!(parts, expected);
    }

    #[test]
    fn shift_picks_everything_in_between() {
        let mut desk = desk();
        desk.spread(id(&desk, "report.pdf"), 4);

        desk.toggle(id(&desk, "Page 1"), false);
        desk.toggle(id(&desk, "Page 4"), true);

        let wanted: Vec<bool> = desk.cards().iter().map(|card| card.wanted).collect();
        assert_eq!(wanted, [true, false, false, false, false, true]);
    }

    #[test]
    fn undo_never_loses_a_scan() {
        let mut desk = desk();
        desk.clear();
        desk.add_scan(scan(3));

        desk.undo();
        assert_eq!(names(&desk), ["Scan 1", "report.pdf", "Scan 2", "Scan 3"]);
        desk.undo();

        assert_eq!(names(&desk), ["Scan 1", "Scan 2", "Scan 3"]);
        assert!(!desk.can_undo());
    }

    fn only(name: &str, page_count: usize) -> Desk {
        let mut desk = Desk::default();
        desk.add_pdfs(vec![name.into()]);
        desk.open_only_pdf(page_count);
        desk
    }

    #[test]
    fn a_pdf_that_was_only_opened_makes_room_for_others() {
        let mut desk = only("a.pdf", 2);
        assert_eq!(names(&desk), ["Page 1", "Page 2"]);
        desk.add_pdfs_beside(vec!["b.pdf".into()], Some(2));
        assert_eq!(names(&desk), ["a.pdf", "b.pdf"]);

        desk.undo();
        assert_eq!(names(&desk), ["Page 1", "Page 2"]);
        desk.move_to(id(&desk, "Page 2"), 0);
        desk.add_pdfs_beside(vec!["b.pdf".into()], Some(2));
        assert_eq!(names(&desk), ["Page 2", "Page 1", "b.pdf"], "what was changed stays");
    }

    #[test]
    fn opening_the_only_pdf_is_not_a_step_to_undo() {
        let mut desk = only("a.pdf", 2);

        desk.undo();

        assert!(desk.cards().is_empty() && !desk.can_undo());
    }

    #[test]
    fn starting_over_brings_back_pages_and_their_order() {
        let mut desk = only("a.pdf", 3);
        assert!(desk.is_fresh(Some(3)) && desk.is_one_untouched_pdf(Some(3)));
        desk.remove(id(&desk, "Page 2"));
        desk.turn(id(&desk, "Page 1"), Turn::right);
        assert!(!desk.is_fresh(Some(3)) && !desk.is_one_untouched_pdf(Some(3)));

        desk.start_over(Some(3));
        assert_eq!(names(&desk), ["Page 1", "Page 2", "Page 3"]);
        assert!(desk.is_fresh(Some(3)));

        desk.add_pdfs(vec!["b.pdf".into()]);
        assert!(!desk.is_fresh(None) && !desk.is_one_untouched_pdf(None));
        desk.start_over(None);
        assert_eq!(names(&desk), ["a.pdf", "b.pdf"]);
        assert!(desk.is_fresh(None));
    }

    #[test]
    fn picks_pages_of_the_only_pdf_by_their_number_in_it() {
        let mut desk = only("a.pdf", 4);
        desk.move_to(id(&desk, "Page 4"), 0);
        desk.remove(id(&desk, "Page 2"));

        desk.want_pages(&[0, 3].into());

        assert_eq!(desk.pages_of_only_pdf(), Some(([0, 2, 3].into(), [0, 3].into())));
        desk.add_pdfs(vec!["b.pdf".into()]);
        assert_eq!(desk.pages_of_only_pdf(), None);
    }
}
