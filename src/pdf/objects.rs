//! Small helpers for walking and renumbering PDF objects.

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object, ObjectId};

/// The most drawing instructions to read at once, in bytes. A tiny file can be made to unpack to more
/// than fits in memory.
pub const MOST_CONTENT: usize = 64 * 1024 * 1024;

/// Follows a reference, or returns the object itself when it is direct. Missing and null
/// objects are both `None`.
pub fn resolve<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    doc.dereference(object).ok().map(|(_, found)| found).filter(|found| !found.is_null())
}

pub fn entry<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    resolve(doc, dict.get(key).ok()?)
}

pub fn dict_entry<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    entry(doc, dict, key)?.as_dict().ok()
}

/// The items of an array entry, or nothing when the entry is missing or not an array.
pub fn array_entry(doc: &Document, dict: &Dictionary, key: &[u8]) -> Vec<Object> {
    entry(doc, dict, key).and_then(|value| value.as_array().ok()).cloned().unwrap_or_default()
}

/// Runs `action` on every dictionary inside `object`, including stream dictionaries.
pub fn visit_dictionaries(object: &mut Object, action: &mut dyn FnMut(&mut Dictionary)) {
    let dict = match object {
        Object::Array(items) => {
            items.iter_mut().for_each(|item| visit_dictionaries(item, action));
            return;
        }
        Object::Dictionary(dict) => dict,
        Object::Stream(stream) => &mut stream.dict,
        _ => return,
    };
    action(dict);
    dict.iter_mut().for_each(|(_, value)| visit_dictionaries(value, action));
}

/// Gives every object a new number, counting up from `first_id`.
///
/// `Document::renumber_objects_with` leaves references to missing objects alone. After a merge
/// those could point at another file's object, so here they become null instead.
pub fn renumber(doc: &mut Document, first_id: u32) {
    let new_ids: HashMap<ObjectId, ObjectId> =
        doc.objects.keys().zip(first_id..).map(|(old, new)| (*old, (new, 0))).collect();
    doc.objects = std::mem::take(&mut doc.objects)
        .into_iter()
        .map(|(id, mut object)| {
            redirect_references(&mut object, &new_ids);
            (new_ids[&id], object)
        })
        .collect();
    doc.trailer.iter_mut().for_each(|(_, value)| redirect_references(value, &new_ids));
    doc.max_id = doc.objects.keys().next_back().map_or(first_id, |id| id.0);
}

fn redirect_references(object: &mut Object, new_ids: &HashMap<ObjectId, ObjectId>) {
    match object {
        Object::Reference(id) => {
            *object = new_ids.get(id).map_or(Object::Null, |new| Object::Reference(*new));
        }
        Object::Array(items) => {
            items.iter_mut().for_each(|item| redirect_references(item, new_ids));
        }
        Object::Dictionary(dict) => {
            dict.iter_mut().for_each(|(_, value)| redirect_references(value, new_ids));
        }
        Object::Stream(stream) => {
            stream.dict.iter_mut().for_each(|(_, value)| redirect_references(value, new_ids));
        }
        _ => {}
    }
}
