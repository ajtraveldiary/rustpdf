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
}

impl PagePicker {
    /// Returns whether other pages were picked.
    pub fn show(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        if *pages.picked() != self.shown {
            *self = Self { text: to_text(pages.picked()), shown: pages.picked().clone(), problem: None };
        }
        let label = ui.colored_label(COLORS.muted, "Pages, such as 1-3, 7");
        let field = theme::text_field(ui, &mut self.text, "", enabled).labelled_by(label.id);
        let mut changed = field.changed();
        if changed {
            // While the text makes no sense no page is picked, so that nothing else is saved by mistake.
            let (picked, problem) = match from_text(&self.text, pages.count()) {
                Ok(picked) => (picked, None),
                Err(problem) => (BTreeSet::new(), Some(problem)),
            };
            self.shown = picked.clone();
            self.problem = problem;
            pages.pick(picked);
        }
        if let Some(problem) = &self.problem {
            ui.colored_label(COLORS.danger, problem);
        }
        ui.horizontal(|ui| {
            let all = enabled && pages.picked().len() < pages.count();
            if theme::text_button(ui, "Pick all", all).clicked() {
                pages.pick((0..pages.count()).collect());
                changed = true;
            }
            if theme::text_button(ui, "Pick none", enabled && !pages.picked().is_empty()).clicked() {
                pages.pick(BTreeSet::new());
                changed = true;
            }
        });
        changed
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
