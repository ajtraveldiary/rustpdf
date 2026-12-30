//! Joins several PDFs into one.

use std::path::{Path, PathBuf};

use crate::pdf::merger::Merger;
use crate::pdf::source::{Source, add_loss_warnings};
use crate::pdf::{IfTaken, PdfError, check_output_is_not_an_input, save_pdf};

#[derive(Debug)]
pub struct MergeReport {
    pub page_count: usize,
    /// Things the user should know about that did not stop the merge.
    pub warnings: Vec<String>,
}

/// Joins `inputs`, in order, into a new PDF at `output`. The inputs are never changed, and
/// `output` is only written once the whole merge has worked.
pub fn merge_files(inputs: &[PathBuf], output: &Path, if_taken: IfTaken) -> Result<MergeReport, PdfError> {
    if inputs.len() < 2 {
        return Err(PdfError::TooFewFiles);
    }
    check_output_is_not_an_input(inputs, output)?;

    let mut warnings = Vec::new();
    let mut merger = Merger::new();
    let mut pages = Vec::new();
    for path in inputs {
        let source = Source::open(path, &mut warnings)?;
        add_loss_warnings(&source.doc, &source.file, &mut warnings);
        pages.extend(merger.add(source, &mut warnings));
    }
    let page_count = pages.len();
    save_pdf(&mut merger.finish(pages), output, if_taken)?;
    Ok(MergeReport { page_count, warnings })
}
