//! Finds out how much of the file each page takes up.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};
use rayon::prelude::*;

use super::uses::is_picture;
use crate::pdf::attributes::inherited_value;
use crate::pdf::prune::whole_document_parts;
use crate::pdf::trim::Trimmer;
use crate::pdf::workers::on_all_cores;
use crate::pdf::{PdfError, Progress};

/// The streams each page needs. They are nearly all of a file.
pub struct PageParts {
    pages: Vec<HashSet<ObjectId>>,
    /// The number of pages that need a stream.
    users: HashMap<ObjectId, u64>,
}

impl PageParts {
    pub fn find(doc: &Document, pages: &[ObjectId], progress: &Progress) -> Result<Self, PdfError> {
        // A link leads to another page, and a signature to the whole document.
        let mut elsewhere = whole_document_parts(doc, pages);
        elsewhere.extend(pages);
        let parts = |page: &ObjectId| {
            progress.check()?;
            Ok(streams_of(doc, *page, &elsewhere))
        };
        let pages: Vec<HashSet<ObjectId>> =
            on_all_cores(|| pages.par_iter().map(parts).collect::<Result<_, PdfError>>())?;
        let mut users = HashMap::new();
        for id in pages.iter().flatten() {
            *users.entry(*id).or_default() += 1;
        }
        Ok(Self { pages, users })
    }

    /// The streams of each page.
    pub fn pages(&self) -> &[HashSet<ObjectId>] {
        &self.pages
    }

    /// The size of each page in bytes, when `doc` makes a file of `file_size`.
    ///
    /// A picture counts in full on every page that shows it. Fonts and whatever else pages share are divided
    /// among them, and so is the little that is not in a stream. What belongs to no page, such as an attached
    /// file, is left out.
    pub fn sizes(&self, doc: &Document, file_size: u64) -> Vec<u64> {
        let streams = doc.objects.values().filter_map(|object| object.as_stream().ok());
        let in_streams: u64 = streams.map(|stream| stream.content.len() as u64).sum();
        let structure = file_size.saturating_sub(in_streams).div_ceil(self.pages.len().max(1) as u64);
        let share = |id: &ObjectId| {
            let Ok(stream) = doc.get_object(*id).and_then(Object::as_stream) else { return 0 };
            let users = if is_picture(stream) { 1 } else { self.users[id] };
            (stream.content.len() as u64).div_ceil(users)
        };
        self.pages.iter().map(|page| structure + page.iter().map(share).sum::<u64>()).collect()
    }
}

/// Follows everything a page refers to, except what is `elsewhere`.
fn streams_of(doc: &Document, id: ObjectId, elsewhere: &HashSet<ObjectId>) -> HashSet<ObjectId> {
    let Ok(page) = doc.get_dictionary(id) else { return HashSet::new() };
    let mut page = page.clone();
    if let Some(resources) = inherited_value(doc, &page, b"Resources") {
        page.set("Resources", resources);
    }
    // Many programs give every page the same list of all pictures.
    let mut trimmer = Trimmer::new(doc);
    trimmer.page(id, &mut page);
    let (trimmed, _) = trimmer.finish();

    let mut streams = HashSet::new();
    let mut seen = HashSet::new();
    let mut pending = Vec::new();
    follow_all(&page, &mut pending);
    while let Some(id) = pending.pop() {
        if elsewhere.contains(&id) || !seen.insert(id) {
            continue;
        }
        let Some(object) = trimmed.get(&id).or_else(|| doc.objects.get(&id)) else { continue };
        if object.as_stream().is_ok() {
            streams.insert(id);
        }
        follow(object, &mut pending);
    }
    streams
}

fn follow(object: &Object, found: &mut Vec<ObjectId>) {
    match object {
        Object::Reference(id) => found.push(*id),
        Object::Array(items) => items.iter().for_each(|item| follow(item, found)),
        Object::Dictionary(dict) => follow_all(dict, found),
        Object::Stream(stream) => follow_all(&stream.dict, found),
        _ => {}
    }
}

fn follow_all(dict: &Dictionary, found: &mut Vec<ObjectId>) {
    // A parent leads to all pages, or to the boxes of a form field on other pages.
    dict.iter().filter(|(key, _)| key.as_slice() != b"Parent").for_each(|(_, value)| follow(value, found));
}
