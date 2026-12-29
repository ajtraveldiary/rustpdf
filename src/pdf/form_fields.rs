//! Walking the fields of a fillable form.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::objects::{array_entry, dict_entry};

/// Every field and sub-field, each listed once.
pub fn field_tree(doc: &Document, fields: &[Object]) -> Vec<ObjectId> {
    let mut found = Vec::new();
    let mut visited = HashSet::new();
    let mut pending = fields.to_vec();
    while let Some(field) = pending.pop() {
        if let Ok(id) = field.as_reference()
            && visited.insert(id)
            && let Ok(dict) = doc.get_dictionary(id)
        {
            pending.extend(array_entry(doc, dict, b"Kids"));
            found.push(id);
        }
    }
    found
}

/// Only a signature field has a dictionary as its value.
pub fn is_signed(doc: &Document, field: ObjectId) -> bool {
    doc.get_dictionary(field).is_ok_and(|field| dict_entry(doc, field, b"V").is_some())
}

/// Whether anything in the PDF was signed digitally. Any change makes a signature invalid.
pub fn has_signature(doc: &Document, catalog: &Dictionary) -> bool {
    let fields = dict_entry(doc, catalog, b"AcroForm").map(|form| array_entry(doc, form, b"Fields"));
    field_tree(doc, &fields.unwrap_or_default()).iter().any(|id| is_signed(doc, *id))
}
