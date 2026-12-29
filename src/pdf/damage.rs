//! Finds page contents that a damaged PDF has lost.
//!
//! `Document::load` skips objects it cannot read, so without this check a page could come out
//! blank, or without its text, and nobody would be told.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use super::attributes::inherited_value;
use super::objects::{array_entry, entry};

/// Entries that do not affect how a page looks or reads, or that lead back out of it.
const IGNORED_KEYS: [&[u8]; 3] = [b"Metadata", b"PieceInfo", b"Parent"];

/// The number of the first page that uses something which could not be read.
pub fn first_damaged_page(doc: &Document, pages: &[ObjectId]) -> Option<usize> {
    // Shared between pages, so that a font used by all of them is only checked once.
    let mut checked = HashSet::new();
    let is_damaged = |page: &ObjectId| {
        doc.get_dictionary(*page)
            .is_ok_and(|page| has_lost_annotation(doc, page) || has_lost_content(doc, page, &mut checked))
    };
    pages.iter().position(is_damaged).map(|index| index + 1)
}

fn has_lost_annotation(doc: &Document, page: &Dictionary) -> bool {
    let is_lost = |item: &Object| item.as_reference().is_ok_and(|id| !doc.has_object(id));
    array_entry(doc, page, b"Annots").iter().any(is_lost)
}

/// Follows everything the page draws with: its content, fonts and images.
fn has_lost_content(doc: &Document, page: &Dictionary, checked: &mut HashSet<ObjectId>) -> bool {
    let resources = inherited_value(doc, page, b"Resources");
    let mut pending: Vec<&Object> = page.get(b"Contents").ok().into_iter().chain(&resources).collect();
    while let Some(object) = pending.pop() {
        match object {
            Object::Reference(id) if checked.insert(*id) => match doc.objects.get(id) {
                Some(target) => pending.push(target),
                None => return true,
            },
            Object::Array(items) => pending.extend(items),
            Object::Dictionary(dict) => pending.extend(relevant_values(dict)),
            Object::Stream(stream) if has_lost_data(doc, stream) => return true,
            Object::Stream(stream) => pending.extend(relevant_values(&stream.dict)),
            _ => {}
        }
    }
    false
}

fn relevant_values(dict: &Dictionary) -> impl Iterator<Item = &Object> {
    dict.iter().filter(|(key, _)| !IGNORED_KEYS.contains(&key.as_slice())).map(|(_, value)| value)
}

/// A stream that came out empty although it does not say it is.
fn has_lost_data(doc: &Document, stream: &Stream) -> bool {
    let stated_length = entry(doc, &stream.dict, b"Length").and_then(|length| length.as_i64().ok());
    stream.content.is_empty() && stated_length != Some(0)
}
