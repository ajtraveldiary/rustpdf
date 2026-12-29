//! Tells pages with text from scans.

use std::collections::HashSet;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::pdf::attributes::inherited_value;
use crate::pdf::objects::{MOST_CONTENT, dict_entry, resolve};

/// Scanner apps may add a line of their own to a scan. A page with no more than that still counts as one.
const MOST_ON_A_SCAN: usize = 60;

/// Whether the text of a page can already be selected.
pub fn has_text(doc: &Document, page_id: ObjectId) -> bool {
    let Ok(page) = doc.get_dictionary(page_id) else { return false };
    let resources = inherited_value(doc, page, b"Resources");
    let resources = resources.as_ref().and_then(|found| resolve(doc, found)?.as_dict().ok());
    let content = doc.get_page_content_with_limit(page_id, MOST_CONTENT).unwrap_or_default();
    // Drawings inside drawings wait here, however deep they are nested. None is followed twice.
    let mut pending = vec![(content, resources)];
    let mut seen = HashSet::new();
    // In bytes. Fonts use one or two for each letter.
    let mut length = 0;
    while let Some((content, resources)) = pending.pop() {
        let Ok(content) = Content::decode(&content) else { continue };
        for operation in &content.operations {
            match operation.operator.as_str() {
                "Tj" | "TJ" | "'" | "\"" => {
                    length += operation.operands.iter().map(text_length).sum::<usize>()
                }
                "Do" => {
                    let name = operation.operands.first().and_then(|name| name.as_name().ok());
                    let drawing = name.zip(resources).and_then(|(name, list)| drawing(doc, name, list));
                    if let Some((id, content, own)) = drawing
                        && seen.insert(id)
                    {
                        pending.push((content, own.or(resources)));
                    }
                }
                _ => {}
            }
            if length > MOST_ON_A_SCAN {
                return true;
            }
        }
    }
    false
}

/// What a drawing consists of, and its own resources if it has them.
fn drawing<'a>(
    doc: &'a Document,
    name: &[u8],
    resources: &Dictionary,
) -> Option<(ObjectId, Vec<u8>, Option<&'a Dictionary>)> {
    let id = dict_entry(doc, resources, b"XObject")?.get(name).ok()?.as_reference().ok()?;
    let stream = doc.get_object(id).ok()?.as_stream().ok()?;
    if stream.dict.get(b"Subtype").ok()?.as_name().ok()? != b"Form" {
        return None;
    }
    let content = stream.get_plain_content_with_limit(MOST_CONTENT).ok()?;
    Some((id, content, dict_entry(doc, &stream.dict, b"Resources")))
}

fn text_length(operand: &Object) -> usize {
    match operand {
        Object::String(text, _) => text.len(),
        Object::Array(items) => items.iter().map(text_length).sum(),
        _ => 0,
    }
}
