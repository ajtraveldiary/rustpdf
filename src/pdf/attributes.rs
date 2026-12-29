//! Page attributes that a PDF may store once, on a parent of many pages.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::objects::resolve;

const INHERITED_KEYS: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];
/// US Letter, which viewers assume for a page that gives no size.
const DEFAULT_PAGE_SIZE: [i64; 4] = [0, 0, 612, 792];

/// Copies fonts, size and rotation onto the page itself, so that it can leave its parent.
pub fn make_page_independent(doc: &mut Document, page_id: ObjectId) -> lopdf::Result<()> {
    let page = doc.get_dictionary(page_id)?;
    let inherited: Vec<(&[u8], Object)> =
        INHERITED_KEYS.into_iter().filter_map(|key| Some((key, inherited_value(doc, page, key)?))).collect();
    let page = doc.get_dictionary_mut(page_id)?;
    page.set("MediaBox", DEFAULT_PAGE_SIZE.map(Object::from).to_vec());
    for (key, value) in inherited {
        page.set(key, value);
    }
    Ok(())
}

pub fn inherited_value(doc: &Document, page: &Dictionary, key: &[u8]) -> Option<Object> {
    let mut node = page;
    let mut visited = HashSet::new();
    loop {
        if let Ok(value) = node.get(key)
            && resolve(doc, value).is_some()
        {
            return Some(value.clone());
        }
        let parent = node.get(b"Parent").and_then(Object::as_reference).ok()?;
        if !visited.insert(parent) {
            return None;
        }
        node = doc.get_dictionary(parent).ok()?;
    }
}
