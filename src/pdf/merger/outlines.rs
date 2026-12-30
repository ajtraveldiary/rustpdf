//! Bookmarks: one entry per file, with that file's own bookmarks beneath it.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, dictionary, text_string};

use crate::pdf::objects::{dict_entry, entry};

pub struct OutlineMerger {
    root: ObjectId,
    files: Vec<ObjectId>,
}

impl OutlineMerger {
    pub fn new(root: ObjectId) -> Self {
        Self { root, files: Vec::new() }
    }

    pub fn add(&mut self, doc: &mut Document, catalog: &Dictionary, title: &str, first_page: ObjectId) {
        let file_entry = doc.new_object_id();
        let mut item = dictionary! {
            "Title" => text_string(title),
            "Parent" => self.root,
            "Dest" => vec![first_page.into(), "Fit".into()],
        };
        let source = dict_entry(doc, catalog, b"Outlines").cloned().unwrap_or_default();
        let children = adopt_children(doc, &source, file_entry);
        if let (Some(first), Some(last)) = (children.first(), children.last()) {
            let shown = entry(doc, &source, b"Count").and_then(|count| count.as_i64().ok());
            let shown = shown.unwrap_or(0).max(children.len() as i64);
            item.set("First", *first);
            item.set("Last", *last);
            // A negative count means the entry starts collapsed.
            item.set("Count", -shown);
        }
        doc.objects.insert(file_entry, Object::Dictionary(item));
        self.files.push(file_entry);
    }

    /// Returns whether there are any bookmarks.
    pub fn finish(self, doc: &mut Document) -> bool {
        let (Some(first), Some(last)) = (self.files.first(), self.files.last()) else {
            return false;
        };
        for pair in self.files.windows(2) {
            set_entry(doc, pair[0], "Next", pair[1]);
            set_entry(doc, pair[1], "Prev", pair[0]);
        }
        let root = dictionary! {
            "Type" => "Outlines", "Count" => self.files.len() as i64, "First" => *first, "Last" => *last,
        };
        doc.objects.insert(self.root, Object::Dictionary(root));
        true
    }
}

/// Moves a file's top-level bookmarks under `parent` and returns them in order.
fn adopt_children(doc: &mut Document, source: &Dictionary, parent: ObjectId) -> Vec<ObjectId> {
    let mut children = Vec::new();
    let mut visited = HashSet::new();
    let mut next = source.get(b"First").and_then(Object::as_reference).ok();
    while let Some(id) = next.filter(|id| visited.insert(*id)) {
        let Ok(child) = doc.get_dictionary_mut(id) else {
            break;
        };
        child.set("Parent", parent);
        next = child.get(b"Next").and_then(Object::as_reference).ok();
        children.push(id);
    }
    children
}

fn set_entry(doc: &mut Document, id: ObjectId, key: &str, value: ObjectId) {
    if let Ok(dict) = doc.get_dictionary_mut(id) {
        dict.set(key, value);
    }
}
