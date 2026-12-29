//! Opens one input PDF and gets it ready to join the others.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::attributes::make_page_independent;
use super::damage::first_damaged_page;
use super::links::make_destinations_explicit;
use super::merge::MergeError;
use super::objects::{dict_entry, entry};

pub struct Source {
    /// File name, for messages.
    pub file: String,
    /// File name without its extension, for the bookmark.
    pub title: String,
    pub doc: Document,
}

impl Source {
    pub fn open(path: &Path, warnings: &mut Vec<String>) -> Result<Self, MergeError> {
        let file = file_label(path.file_name(), path);
        let title = file_label(path.file_stem(), path);
        let unreadable = |source| MergeError::Unreadable { file: file.clone(), source };

        let mut doc = match Document::load(path) {
            Ok(doc) => doc,
            Err(lopdf::Error::InvalidPassword) => return Err(MergeError::PasswordRequired { file }),
            Err(error) => return Err(unreadable(error)),
        };
        // A file that needs a password loads without its contents.
        if doc.trailer.has(b"Encrypt") && !doc.was_encrypted() {
            return Err(MergeError::PasswordRequired { file });
        }
        let pages: Vec<ObjectId> = doc.page_iter().collect();
        if pages.is_empty() {
            return Err(MergeError::NoPages { file });
        }
        add_warnings(&doc, pages.len(), &file, warnings);
        for page in &pages {
            make_page_independent(&mut doc, *page).map_err(unreadable)?;
        }
        if let Some(page) = first_damaged_page(&doc, &pages) {
            warnings.push(format!(
                "{file}: part of page {page} could not be read, so text or images may be missing. Check this file's pages."
            ));
        }
        make_destinations_explicit(&mut doc);
        Ok(Self { file, title, doc })
    }
}

fn file_label(name: Option<&std::ffi::OsStr>, path: &Path) -> String {
    name.unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn add_warnings(doc: &Document, pages_found: usize, file: &str, warnings: &mut Vec<String>) {
    if doc.was_encrypted() {
        warnings.push(format!("{file}: its restrictions on printing or editing are not in the merged file."));
    }
    if doc.xref_recovery.is_some() {
        warnings.push(format!("{file}: this file was damaged and had to be repaired. Check its pages."));
    }
    let Ok(catalog) = doc.catalog() else {
        return;
    };
    let pages_expected = pages_expected(doc, catalog);
    if pages_expected > pages_found {
        warnings.push(format!("{file}: only {pages_found} of its {pages_expected} pages could be read."));
    }
    let names = dict_entry(doc, catalog, b"Names");
    let has_names = |kind: &[u8]| names.is_some_and(|names| entry(doc, names, kind).is_some());
    if has_names(b"JavaScript") {
        warnings.push(format!(
            "{file}: its scripts are not in the merged file. Form fields may stop calculating."
        ));
    }
    if has_names(b"EmbeddedFiles") {
        warnings.push(format!("{file}: files attached to this PDF are not in the merged file."));
    }
}

fn pages_expected(doc: &Document, catalog: &Dictionary) -> usize {
    dict_entry(doc, catalog, b"Pages")
        .and_then(|root| entry(doc, root, b"Count"))
        .and_then(|count| Object::as_i64(count).ok())
        .and_then(|count| usize::try_from(count).ok())
        .unwrap_or(0)
}
