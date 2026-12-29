//! The PDFs to merge, in order, with undo.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

const MAX_UNDO_STEPS: usize = 50;

/// Tells list entries apart, even when the same PDF was added twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId(u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfFile {
    pub id: FileId,
    pub path: PathBuf,
}

impl PdfFile {
    pub fn name(&self) -> String {
        file_name(&self.path)
    }
}

#[derive(Default)]
pub struct FileList {
    files: Vec<PdfFile>,
    earlier: Vec<Vec<PdfFile>>,
    next_id: u64,
}

impl FileList {
    pub fn files(&self) -> &[PdfFile] {
        &self.files
    }

    pub fn position(&self, id: FileId) -> Option<usize> {
        self.files.iter().position(|file| file.id == id)
    }

    pub fn add(&mut self, paths: Vec<PathBuf>) {
        let first_id = self.next_id;
        self.next_id += paths.len() as u64;
        let added = (first_id..).zip(paths).map(|(id, path)| PdfFile { id: FileId(id), path });
        self.replace(self.files.iter().cloned().chain(added).collect());
    }

    pub fn remove(&mut self, id: FileId) {
        self.replace(self.files.iter().filter(|file| file.id != id).cloned().collect());
    }

    /// Moves a file so that it ends up at position `to`.
    pub fn move_to(&mut self, id: FileId, to: usize) {
        let Some(from) = self.position(id) else {
            return;
        };
        let mut files = self.files.clone();
        let file = files.remove(from);
        files.insert(to.min(files.len()), file);
        self.replace(files);
    }

    pub fn sort_by_name(&mut self) {
        let mut files = self.files.clone();
        files.sort_by(|a, b| compare_names(&a.name(), &b.name()));
        self.replace(files);
    }

    pub fn clear(&mut self) {
        self.replace(Vec::new());
    }

    pub fn can_undo(&self) -> bool {
        !self.earlier.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(files) = self.earlier.pop() {
            self.files = files;
        }
    }

    fn replace(&mut self, files: Vec<PdfFile>) {
        if files == self.files {
            return;
        }
        self.earlier.push(std::mem::replace(&mut self.files, files));
        if self.earlier.len() > MAX_UNDO_STEPS {
            self.earlier.remove(0);
        }
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// Orders names the way File Explorer does: "Part 2" comes before "Part 10".
fn compare_names(a: &str, b: &str) -> Ordering {
    let (a_lower, b_lower) = (a.to_lowercase(), b.to_lowercase());
    let (mut left, mut right) = (a_lower.as_str(), b_lower.as_str());
    while !left.is_empty() && !right.is_empty() {
        let (left_part, left_rest) = split_part(left);
        let (right_part, right_rest) = split_part(right);
        let order = match (number(left_part), number(right_part)) {
            (Some(x), Some(y)) => x.len().cmp(&y.len()).then_with(|| x.cmp(y)),
            _ => left_part.cmp(right_part),
        };
        if order.is_ne() {
            return order;
        }
        (left, right) = (left_rest, right_rest);
    }
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

/// Splits off the leading run of digits, or of anything else.
fn split_part(text: &str) -> (&str, &str) {
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    let end = text.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(text.len());
    text.split_at(end)
}

/// The digits of a number without leading zeros, so that any length can be compared.
fn number(part: &str) -> Option<&str> {
    part.starts_with(|c: char| c.is_ascii_digit()).then(|| part.trim_start_matches('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> FileList {
        let mut list = FileList::default();
        list.add(names.iter().map(PathBuf::from).collect());
        list
    }

    fn names(list: &FileList) -> Vec<String> {
        list.files().iter().map(PdfFile::name).collect()
    }

    #[test]
    fn moves_a_file_to_a_position() {
        for (from, to, expected) in [
            (0, 2, ["b", "c", "a"]),
            (0, 1, ["b", "a", "c"]),
            (2, 0, ["c", "a", "b"]),
            (1, 1, ["a", "b", "c"]),
            (0, 99, ["b", "c", "a"]),
        ] {
            let mut list = list(&["a", "b", "c"]);
            list.move_to(list.files()[from].id, to);
            assert_eq!(names(&list), expected, "moving {from} to {to}");
        }
    }

    #[test]
    fn undo_steps_back_through_every_change() {
        let mut list = list(&["b", "a"]);
        list.sort_by_name();
        list.remove(list.files()[0].id);
        list.clear();

        for expected in [vec!["b"], vec!["a", "b"], vec!["b", "a"], vec![]] {
            assert!(list.can_undo());
            list.undo();
            assert_eq!(names(&list), expected);
        }
        assert!(!list.can_undo());
    }

    #[test]
    fn a_change_that_does_nothing_is_not_an_undo_step() {
        let mut list = list(&["a", "b"]);
        list.sort_by_name();
        list.move_to(list.files()[0].id, 0);
        list.undo();

        assert!(list.files().is_empty());
    }

    #[test]
    fn the_same_pdf_added_twice_can_be_removed_once() {
        let mut list = list(&["a", "b", "a"]);
        list.remove(list.files()[0].id);

        assert_eq!(names(&list), ["b", "a"]);
    }

    #[test]
    fn sorts_numbers_in_names_by_value() {
        let mut list = list(&["Part 10.pdf", "part 2.pdf", "Part 01.pdf", "Annex.pdf", "Part.pdf"]);
        list.sort_by_name();

        assert_eq!(names(&list), ["Annex.pdf", "Part 01.pdf", "part 2.pdf", "Part 10.pdf", "Part.pdf"]);
    }
}
