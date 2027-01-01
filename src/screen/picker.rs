//! Choosing pages by typing them, such as "1-3, 7". It follows what is picked in the grid, and the other
//! way around.

use std::collections::BTreeSet;

use eframe::egui;

use super::pages::Pages;
use crate::theme::{self, COLORS};

#[derive(Default)]
pub struct PagePicker {
    text: String,
    /// The pages that `text` stands for.
    shown: BTreeSet<usize>,
    problem: Option<String>,
    /// Whether an empty field means every page, rather than none.
    empty_is_all: bool,
}

/// What there is to pick from. Pages count from zero.
pub struct Choice {
    pub picked: BTreeSet<usize>,
    /// Those that have not been removed.
    pub left: BTreeSet<usize>,
    /// The number of pages in the original.
    pub count: usize,
}

impl PagePicker {
    /// One whose field is empty as long as every page is picked.
    pub fn for_exceptions() -> Self {
        Self { empty_is_all: true, ..Self::default() }
    }

    /// The field, and buttons to pick everything or nothing. Returns whether other pages were picked.
    pub fn show(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        let all: BTreeSet<usize> = (0..pages.count()).collect();
        let choice = Choice { picked: pages.picked().clone(), left: all.clone(), count: pages.count() };
        let mut picked = self.field(ui, &choice, enabled);
        ui.horizontal(|ui| {
            let can_add = enabled && pages.picked().len() < pages.count();
            if theme::text_button(ui, "Pick all", can_add).clicked() {
                picked = Some(all);
            }
            if theme::text_button(ui, "Pick none", enabled && !pages.picked().is_empty()).clicked() {
                picked = Some(BTreeSet::new());
            }
        });
        picked.map(|picked| pages.pick(picked)).is_some()
    }

    /// Returns what to pick from now on, if the text was changed.
    pub fn field(&mut self, ui: &mut egui::Ui, choice: &Choice, enabled: bool) -> Option<BTreeSet<usize>> {
        if choice.picked != self.shown {
            let is_empty = self.empty_is_all && choice.picked == choice.left;
            let text = if is_empty { String::new() } else { to_text(&choice.picked) };
            *self = Self { text, shown: choice.picked.clone(), problem: None, ..*self };
        }
        let label = ui.colored_label(COLORS.muted, "Pages, such as 1-3, 7");
        let is_all = self.empty_is_all && self.text.is_empty() && choice.picked == choice.left;
        let field = theme::text_field(ui, &mut self.text, if is_all { "All pages" } else { "" }, enabled)
            .labelled_by(label.id);
        if field.changed() {
            // While the text makes no sense no page is picked, so that nothing else is saved by mistake.
            let (picked, problem) = match self.read(choice) {
                Ok(picked) => (picked, None),
                Err(problem) => (BTreeSet::new(), Some(problem)),
            };
            self.shown = picked;
            self.problem = problem;
        }
        if let Some(problem) = &self.problem {
            ui.colored_label(COLORS.danger, problem);
        }
        field.changed().then(|| self.shown.clone())
    }

    fn read(&self, choice: &Choice) -> Result<BTreeSet<usize>, String> {
        if self.empty_is_all && self.text.trim().is_empty() {
            return Ok(choice.left.clone());
        }
        let picked = from_text(&self.text, choice.count)?;
        match picked.difference(&choice.left).next() {
            Some(page) => Err(format!("You removed page {}. Undo or Start over brings it back.", page + 1)),
            None => Ok(picked),
        }
    }
}

/// Counts from one in the text, and from zero in the set.
fn to_text(pages: &BTreeSet<usize>) -> String {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for page in pages.iter().map(|page| page + 1) {
        match ranges.last_mut() {
            Some((_, end)) if *end + 1 == page => *end = page,
            _ => ranges.push((page, page)),
        }
    }
    let range = |(start, end): &(usize, usize)| {
        if start == end { start.to_string() } else { format!("{start}-{end}") }
    };
    ranges.iter().map(range).collect::<Vec<_>>().join(", ")
}

fn from_text(text: &str, count: usize) -> Result<BTreeSet<usize>, String> {
    let mut pages = BTreeSet::new();
    let parts = text.split([',', ';']).map(str::trim).filter(|part| !part.is_empty());
    for part in parts {
        let (start, end) = part.split_once(['-', '–']).unwrap_or((part, part));
        let number = |text: &str| {
            text.trim().parse::<usize>().map_err(|_| format!("\"{part}\" is not a page or a range like 2-5."))
        };
        let (start, end) = (number(start)?, number(end)?);
        if start == 0 || end > count || start > count {
            return Err(format!("This PDF has pages 1 to {count}."));
        }
        if start > end {
            return Err(format!("Write {part} the other way around."));
        }
        pages.extend(start - 1..end);
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pages_and_ranges() {
        for (text, expected) in [
            ("1-3, 7", vec![0, 1, 2, 6]),
            (" 2 ", vec![1]),
            ("7,1;2-2", vec![0, 1, 6]),
            ("4 – 5,", vec![3, 4]),
            ("", vec![]),
        ] {
            assert_eq!(from_text(text, 9), Ok(expected.into_iter().collect()), "{text:?}");
        }
    }

    #[test]
    fn refuses_what_is_not_in_the_pdf() {
        for text in ["0", "10", "8-10", "5-2", "a", "1-", "-3", "1-2-3", "99999999999999999999999"] {
            assert!(from_text(text, 9).is_err(), "{text:?}");
        }
    }

    #[test]
    fn writes_the_shortest_text() {
        for text in ["1-3, 7", "2", "1-2, 4-9", ""] {
            assert_eq!(to_text(&from_text(text, 9).unwrap()), text);
        }
        assert_eq!(to_text(&from_text("3,2,1", 9).unwrap()), "1-3");
    }
}
