//! Links that refer to a place by name.
//!
//! Names are only unique within one file ("section.1" is in most LaTeX PDFs), so each named
//! link is rewritten to point straight at its page before the files are joined.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::objects::{array_entry, dict_entry, resolve, visit_dictionaries};

type Destinations = HashMap<Vec<u8>, Object>;
/// Names that are stored as objects of their own, which links refer to.
type StoredNames = HashMap<ObjectId, Vec<u8>>;

pub fn make_destinations_explicit(doc: &mut Document) {
    let destinations = named_destinations(doc);
    if destinations.is_empty() {
        return;
    }
    let stored_names: StoredNames =
        doc.objects.iter().filter_map(|(id, object)| Some((*id, name_bytes(object)?.clone()))).collect();
    let mut rewrite = |dict: &mut Dictionary| {
        replace_name(dict, b"Dest", &destinations, &stored_names);
        if dict.get(b"S").and_then(Object::as_name).is_ok_and(|kind| kind == b"GoTo") {
            replace_name(dict, b"D", &destinations, &stored_names);
        }
    };
    doc.objects.values_mut().for_each(|object| visit_dictionaries(object, &mut rewrite));
}

fn replace_name(dict: &mut Dictionary, key: &[u8], destinations: &Destinations, stored_names: &StoredNames) {
    let name = match dict.get(key) {
        Ok(Object::Reference(id)) => stored_names.get(id),
        Ok(object) => name_bytes(object),
        Err(_) => None,
    };
    if let Some(destination) = name.and_then(|name| destinations.get(name)) {
        dict.set(key, destination.clone());
    }
}

fn name_bytes(object: &Object) -> Option<&Vec<u8>> {
    match object {
        Object::Name(name) | Object::String(name, _) => Some(name),
        _ => None,
    }
}

fn named_destinations(doc: &Document) -> Destinations {
    let Ok(catalog) = doc.catalog() else {
        return Destinations::new();
    };
    let old_style = dict_entry(doc, catalog, b"Dests")
        .into_iter()
        .flat_map(Dictionary::iter)
        .map(|(name, value)| (name.clone(), value.clone()));
    let name_tree = dict_entry(doc, catalog, b"Names")
        .and_then(|names| dict_entry(doc, names, b"Dests"))
        .map(|root| name_tree_entries(doc, root))
        .unwrap_or_default();
    old_style
        .chain(name_tree)
        .filter_map(|(name, value)| Some((name, explicit_destination(doc, &value)?)))
        .collect()
}

/// A named destination is an array, or a dictionary holding that array under `D`.
fn explicit_destination(doc: &Document, value: &Object) -> Option<Object> {
    let value = resolve(doc, value)?;
    let array = match value {
        Object::Dictionary(dict) => resolve(doc, dict.get(b"D").ok()?)?,
        other => other,
    };
    array.as_array().is_ok().then(|| array.clone())
}

fn name_tree_entries(doc: &Document, root: &Dictionary) -> Vec<(Vec<u8>, Object)> {
    let mut entries = Vec::new();
    let mut visited = HashSet::new();
    let mut pending = vec![root.clone()];
    while let Some(node) = pending.pop() {
        for pair in array_entry(doc, &node, b"Names").as_chunks::<2>().0 {
            if let Some(Object::String(name, _)) = resolve(doc, &pair[0]) {
                entries.push((name.clone(), pair[1].clone()));
            }
        }
        for kid in array_entry(doc, &node, b"Kids") {
            if let Ok(id) = kid.as_reference()
                && visited.insert(id)
                && let Ok(kid) = doc.get_dictionary(id)
            {
                pending.push(kid.clone());
            }
        }
    }
    entries
}
