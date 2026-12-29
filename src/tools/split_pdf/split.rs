//! Cuts a PDF into several.

use std::path::Path;

use crate::pdf::source::{Source, add_loss_warnings, add_signature_warning};
use crate::pdf::{
    IfTaken, PageChoice, PdfError, Progress, Taker, Turn, may_hold_more_warning, save_folder, save_pdf,
};

/// Leaves room for the page numbers in a file name, which Windows limits to 255.
const MAX_TITLE: usize = 120;

#[derive(Debug)]
pub struct SplitReport {
    pub file_count: usize,
    pub page_count: usize,
    pub warnings: Vec<String>,
}

/// Puts every `size` pages of `input` in a PDF of their own, all in the new folder `output`.
pub fn split_every(
    input: &Path,
    size: usize,
    output: &Path,
    progress: &Progress,
) -> Result<SplitReport, PdfError> {
    let mut warnings = Vec::new();
    let source = Source::open(input, &mut warnings)?;
    add_loss_warnings(&source.doc, &source.file, &mut warnings);
    add_signature_warning(&source.doc, &source.file, &mut warnings);
    let page_count = source.doc.page_iter().count();
    let title: String = source.title.chars().take(MAX_TITLE).collect();
    let starts: Vec<usize> = (0..page_count).step_by(size.max(1)).collect();
    progress.begin(starts.len());
    let taker = Taker::new(&source.doc);
    let may_hold_more = save_folder(output, |folder| {
        let mut may_hold_more = false;
        for start in &starts {
            let end = (start + size.max(1)).min(page_count);
            let pages: Vec<PageChoice> =
                (*start..end).map(|page| PageChoice { page, turn: Turn::default() }).collect();
            let name = match pages.len() {
                1 => format!("{title}, page {end}.pdf"),
                _ => format!("{title}, pages {}-{end}.pdf", start + 1),
            };
            let mut taken = taker.take(&pages);
            may_hold_more |= taken.may_hold_more;
            save_pdf(&mut taken.doc, &folder.join(name), IfTaken::Refuse)?;
            progress.step()?;
        }
        Ok(may_hold_more)
    })?;
    if may_hold_more {
        warnings.push(may_hold_more_warning(&source.file));
    }
    Ok(SplitReport { file_count: starts.len(), page_count, warnings })
}
