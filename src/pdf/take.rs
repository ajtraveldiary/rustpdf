//! Makes a PDF from some pages of another: fewer of them, in another order, or turned.
//!
//! Only what the chosen pages need is copied. Nothing of a page that was left out may stay behind in
//! the file, because people also split PDFs to keep a part of them private.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};

use super::objects::entry;
use super::prune::{Pruned, Pruner, whole_document_parts};
use super::source::{Source, add_loss_warnings, add_signature_warning};
use super::{IfTaken, PdfError, check_output_is_not_an_input, save_pdf};

/// Quarter turns to the right.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Turn(u8);

impl Turn {
    pub fn right(self) -> Self {
        Self((self.0 + 1) % 4)
    }

    pub fn left(self) -> Self {
        Self((self.0 + 3) % 4)
    }

    pub fn degrees(self) -> u16 {
        u16::from(self.0) * 90
    }

    /// Whether width and height trade places.
    pub fn is_sideways(self) -> bool {
        self.0 % 2 == 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageChoice {
    /// Its place in the original, counting from zero.
    pub page: usize,
    pub turn: Turn,
}

/// Saves the chosen pages of `input`, in the order given, as a new PDF. Returns warnings.
pub fn save_pages(
    input: &Path,
    choices: &[PageChoice],
    output: &Path,
    if_taken: IfTaken,
) -> Result<Vec<String>, PdfError> {
    if choices.is_empty() {
        return Err(PdfError::NoPagesChosen);
    }
    check_output_is_not_an_input(&[input.to_path_buf()], output)?;
    let mut warnings = Vec::new();
    let source = Source::open(input, &mut warnings)?;
    let page_count = source.doc.page_iter().count();
    if choices.iter().any(|choice| choice.page >= page_count) {
        return Err(PdfError::PagesDiffer { file: source.file });
    }
    let chosen: HashSet<usize> = choices.iter().map(|choice| choice.page).collect();
    if (0..page_count).any(|page| !chosen.contains(&page)) {
        add_loss_warnings(&source.doc, &source.file, &mut warnings);
    }
    add_signature_warning(&source.doc, &source.file, &mut warnings);
    let mut taken = Taker::new(&source.doc).take(choices);
    if taken.may_hold_more {
        warnings.push(may_hold_more_warning(&source.file));
    }
    save_pdf(&mut taken.doc, output, if_taken)?;
    Ok(warnings)
}

pub struct Taken {
    pub doc: Document,
    /// Whether pictures of other pages may still be in it, because a page could not be read.
    pub may_hold_more: bool,
}

pub fn may_hold_more_warning(file: &str) -> String {
    format!(
        "{file}: not all of it could be read, so pictures from pages you left out may still be hidden in the new file."
    )
}

/// Makes documents from some pages of another.
pub struct Taker<'a> {
    source: &'a Document,
    pages: Vec<ObjectId>,
    /// What leads to every page, and so may not be copied along with a few.
    whole_document: HashSet<ObjectId>,
}

impl<'a> Taker<'a> {
    /// The pages of `source` must be independent of their parents, as `Source::open` leaves them.
    pub fn new(source: &'a Document) -> Self {
        let pages: Vec<ObjectId> = source.page_iter().collect();
        let whole_document = whole_document_parts(source, &pages);
        Self { source, pages, whole_document }
    }

    pub fn take(&self, choices: &[PageChoice]) -> Taken {
        let Self { source, pages: all, whole_document } = self;
        let chosen: Vec<(ObjectId, Turn)> =
            choices.iter().filter_map(|choice| Some((*all.get(choice.page)?, choice.turn))).collect();
        let kept: Vec<ObjectId> = chosen.iter().map(|(id, _)| *id).collect();
        let mut pruner = Pruner::new(source, all, &kept);

        let root = (source.max_id + 1, 0);
        let catalog_id = (source.max_id + 2, 0);
        let mut edits = BTreeMap::new();
        for (id, turn) in chosen {
            let mut page = pruner.page(id);
            page.set("Parent", root);
            if turn != Turn::default() {
                page.set("Rotate", (rotation(source, &page) + i64::from(turn.degrees())).rem_euclid(360));
            }
            edits.insert(id, Object::Dictionary(page));
        }
        let mut catalog = pruner.catalog();
        catalog.set("Pages", root);
        if kept != *all {
            // These number the pages by their place in the original.
            catalog.remove(b"PageLabels");
        }
        let kids: Vec<Object> = kept.into_iter().map(Object::Reference).collect();
        let pages = dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids };
        edits.insert(root, Object::Dictionary(pages));
        edits.insert(catalog_id, Object::Dictionary(catalog));
        let is_partial = pruner.is_needed();
        let Pruned { edits: more_edits, mut gone, may_hold_more } = pruner.finish();
        if is_partial {
            gone.extend(whole_document);
        }
        edits.extend(more_edits);

        let mut doc = Document::with_version(source.version.clone());
        doc.trailer.set("Root", catalog_id);
        if let Ok(info) = source.trailer.get(b"Info") {
            doc.trailer.set("Info", info.clone());
        }
        doc.max_id = catalog_id.0;
        copy_reachable(source, &mut doc, edits, &gone);
        Taken { doc, may_hold_more }
    }
}

fn rotation(doc: &Document, page: &Dictionary) -> i64 {
    entry(doc, page, b"Rotate").and_then(|value| value.as_i64().ok()).unwrap_or(0)
}

/// Copies whatever the trailer of `doc` leads to. `edits` go before the originals, and references to
/// what is `gone` become null.
fn copy_reachable(
    source: &Document,
    doc: &mut Document,
    mut edits: BTreeMap<ObjectId, Object>,
    gone: &HashSet<ObjectId>,
) {
    let mut pending = Vec::new();
    doc.trailer.iter_mut().for_each(|(_, value)| follow(value, gone, &mut pending));
    while let Some(id) = pending.pop() {
        if doc.objects.contains_key(&id) {
            continue;
        }
        if let Some(mut object) = edits.remove(&id).or_else(|| source.objects.get(&id).cloned()) {
            follow(&mut object, gone, &mut pending);
            doc.objects.insert(id, object);
        }
    }
}

fn follow(object: &mut Object, gone: &HashSet<ObjectId>, found: &mut Vec<ObjectId>) {
    match object {
        Object::Reference(id) if gone.contains(id) => *object = Object::Null,
        Object::Reference(id) => found.push(*id),
        Object::Array(items) => items.iter_mut().for_each(|item| follow(item, gone, found)),
        Object::Dictionary(dict) => dict.iter_mut().for_each(|(_, value)| follow(value, gone, found)),
        Object::Stream(stream) => stream.dict.iter_mut().for_each(|(_, value)| follow(value, gone, found)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_turns_make_a_full_circle() {
        let once = Turn::default().right();

        assert_eq!(once.degrees(), 90);
        assert!(once.is_sideways());
        assert_eq!(once.left(), Turn::default());
        assert_eq!(Turn::default().left().degrees(), 270);
        assert_eq!(once.right().right().right(), Turn::default());
    }
}
