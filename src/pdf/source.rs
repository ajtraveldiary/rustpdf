//! Opens one input PDF and gets its pages ready to be copied elsewhere.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::PdfError;
use super::attributes::make_page_independent;
use super::damage::first_damaged_page;
use super::form_fields::has_signature;
use super::links::make_destinations_explicit;
use super::objects::{dict_entry, entry};

pub struct Source {
    /// File name, for messages.
    pub file: String,
    /// File name without its extension, for the bookmark.
    pub title: String,
    pub doc: Document,
}

/// Opens a PDF as it is. One that needs a password is refused.
pub fn load(path: &Path) -> Result<Document, PdfError> {
    let file = || file_label(path.file_name(), path);
    let doc = match Document::load(path) {
        Ok(doc) => doc,
        Err(lopdf::Error::InvalidPassword) => return Err(PdfError::PasswordRequired { file: file() }),
        Err(source) => return Err(PdfError::Unreadable { file: file(), source }),
    };
    // A file that needs a password loads without its contents.
    if doc.trailer.has(b"Encrypt") && !doc.was_encrypted() {
        return Err(PdfError::PasswordRequired { file: file() });
    }
    Ok(doc)
}

impl Source {
    pub fn open(path: &Path, warnings: &mut Vec<String>) -> Result<Self, PdfError> {
        let file = file_label(path.file_name(), path);
        let title = file_label(path.file_stem(), path);
        let unreadable = |source| PdfError::Unreadable { file: file.clone(), source };

        let mut doc = load(path)?;
        let pages: Vec<ObjectId> = doc.page_iter().collect();
        if pages.is_empty() {
            return Err(PdfError::NoPages { file });
        }
        add_opening_warnings(&doc, &pages, &file, warnings);
        for page in &pages {
            make_page_independent(&mut doc, *page).map_err(unreadable)?;
        }
        make_destinations_explicit(&mut doc);
        Ok(Self { file, title, doc })
    }
}

fn file_label(name: Option<&std::ffi::OsStr>, path: &Path) -> String {
    name.unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Says what is wrong with a file that could be opened, and what its copy will not have.
pub fn add_opening_warnings(doc: &Document, pages: &[ObjectId], file: &str, warnings: &mut Vec<String>) {
    if doc.was_encrypted() {
        warnings.push(format!("{file}: its restrictions on printing or editing are not in the new file."));
    }
    add_damage_warnings(doc, pages, file, warnings);
}

pub fn add_damage_warnings(doc: &Document, pages: &[ObjectId], file: &str, warnings: &mut Vec<String>) {
    if doc.xref_recovery.is_some() {
        warnings.push(format!("{file}: this file was damaged and had to be repaired. Check its pages."));
    }
    if let Some(page) = first_damaged_page(doc, pages) {
        warnings.push(format!(
            "{file}: part of page {page} could not be read, so text or images may be missing. Check this file's pages."
        ));
    }
    let Ok(catalog) = doc.catalog() else {
        return;
    };
    let pages_found = pages.len();
    let pages_expected = pages_expected(doc, catalog);
    if pages_expected > pages_found {
        warnings.push(format!("{file}: only {pages_found} of its {pages_expected} pages could be read."));
    }
}

/// Says what is lost when pages leave their file and become part of another.
pub fn add_loss_warnings(doc: &Document, file: &str, warnings: &mut Vec<String>) {
    let Ok(catalog) = doc.catalog() else {
        return;
    };
    let names = dict_entry(doc, catalog, b"Names");
    let has_names = |kind: &[u8]| names.is_some_and(|names| entry(doc, names, kind).is_some());
    if has_names(b"JavaScript") {
        warnings
            .push(format!("{file}: its scripts are not in the new file. Form fields may stop calculating."));
    }
    if has_names(b"EmbeddedFiles") {
        warnings.push(format!("{file}: files attached to this PDF are not in the new file."));
    }
}

pub fn add_signature_warning(doc: &Document, file: &str, warnings: &mut Vec<String>) {
    if doc.catalog().is_ok_and(|catalog| has_signature(doc, catalog)) {
        warnings.push(format!("{file}: its digital signature is no longer valid in the new file."));
    }
}

fn pages_expected(doc: &Document, catalog: &Dictionary) -> usize {
    dict_entry(doc, catalog, b"Pages")
        .and_then(|root| entry(doc, root, b"Count"))
        .and_then(|count| Object::as_i64(count).ok())
        .and_then(|count| usize::try_from(count).ok())
        .unwrap_or(0)
}
