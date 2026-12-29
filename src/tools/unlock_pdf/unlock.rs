//! Makes a copy of a PDF without its password. The password has to be known.

use std::path::Path;

use lopdf::{Document, Error, ObjectId};

use crate::pdf::output::file_name;
use crate::pdf::source::{add_damage_warnings, add_signature_warning};
use crate::pdf::{IfTaken, PdfError, check_output_is_not_an_input, save_pdf};

/// `password` is only used if the PDF does not open without one. Returns warnings.
pub fn remove_password(
    input: &Path,
    password: &str,
    output: &Path,
    if_taken: IfTaken,
) -> Result<Vec<String>, PdfError> {
    check_output_is_not_an_input(&[input.to_path_buf()], output)?;
    let file = file_name(input);
    let unreadable = |source| PdfError::Unreadable { file: file.clone(), source };
    let is_locked = |doc: &Document| doc.trailer.has(b"Encrypt") && !doc.was_encrypted();
    let mut opened = match Document::load(input) {
        Ok(doc) if is_locked(&doc) => None,
        Ok(doc) => Some(doc),
        Err(Error::InvalidPassword) => None,
        Err(error) => return Err(unreadable(error)),
    };
    if opened.is_none() {
        opened = match Document::load_with_password(input, password) {
            Ok(doc) if is_locked(&doc) => None,
            Ok(doc) => Some(doc),
            Err(Error::InvalidPassword) => None,
            Err(error) => return Err(unreadable(error)),
        };
    }
    let Some(mut original) = opened else {
        return Err(PdfError::WrongPassword { file });
    };
    if !original.was_encrypted() {
        return Err(PdfError::NotProtected { file });
    }
    let pages: Vec<ObjectId> = original.page_iter().collect();
    let mut warnings = Vec::new();
    add_damage_warnings(&original, &pages, &file, &mut warnings);
    add_signature_warning(&original, &file, &mut warnings);

    // A fresh document, so that nothing about the encryption is carried along.
    let mut copy = Document::with_version(original.version.clone());
    for key in [b"Root".as_slice(), b"Info"] {
        if let Ok(value) = original.trailer.get(key) {
            copy.trailer.set(key, value.clone());
        }
    }
    copy.max_id = original.max_id;
    copy.objects = std::mem::take(&mut original.objects);
    copy.prune_objects();
    save_pdf(&mut copy, output, if_taken)?;
    Ok(warnings)
}
