use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::output::file_name;

/// Why a file could not be made. The messages are shown to the user as they are.
#[derive(Debug, Error)]
pub enum PdfError {
    #[error("Add at least two PDFs to merge.")]
    TooFewFiles,
    #[error("Choose at least one page.")]
    NoPagesChosen,
    #[error("{file} is one of the originals. Save the result under another name.")]
    OutputIsInput { file: String },
    #[error("{file} needs a password. Make a copy with Remove password first, then use that.")]
    PasswordRequired { file: String },
    #[error("That password does not open {file}.")]
    WrongPassword { file: String },
    #[error("{file} has no password or restrictions to remove.")]
    NotProtected { file: String },
    #[error("{file} could not be read as a PDF: {source}")]
    Unreadable { file: String, source: lopdf::Error },
    #[error("{file} could not be read as a PDF.")]
    NotDrawable { file: String },
    #[error("{file} could not be read as a picture: {source}")]
    UnreadablePicture { file: String, source: image::ImageError },
    #[error("{file} has no pages.")]
    NoPages { file: String },
    #[error("{file} is damaged, or it was changed after you opened it. Open it again and check its pages.")]
    PagesDiffer { file: String },
    #[error("Page {page} could not be drawn, so nothing was saved.")]
    PageNotDrawn { page: usize },
    #[error("{file} is already about as small as it gets, so nothing was saved.")]
    AlreadySmall { file: String },
    #[error("The pages of {file} are smaller than that already, so nothing was saved.")]
    WithinLimit { file: String },
    #[error("Another {file} was put in this folder, and it was left alone. Try again to choose what to do.")]
    NameTaken { file: String },
    #[error("Could not save {}: {source}", path.display())]
    Save { path: PathBuf, source: io::Error },
    /// The user stopped it, so there is nothing to tell them.
    #[error("Stopped.")]
    Cancelled,
}

impl PdfError {
    /// Why writing to `path` failed.
    pub fn saving(path: &Path, source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::AlreadyExists => Self::NameTaken { file: file_name(path) },
            _ => Self::Save { path: path.to_path_buf(), source },
        }
    }
}
