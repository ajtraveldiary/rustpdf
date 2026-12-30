//! Makes a PDF smaller: pictures lose detail that can hardly be seen, and the rest is packed tighter.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;

use super::limit::pictures_within;
use super::pages::PageParts;
use super::shrink::{Quality, shrink};
use super::size_text;
use super::uses::{Size, picture_sizes};
use crate::pdf::output::file_name;
use crate::pdf::source::{add_opening_warnings, add_signature_warning, load};
use crate::pdf::workers::{LargeWork, on_all_cores};
use crate::pdf::{IfTaken, PdfError, Progress, check_output_is_not_an_input, save_file};

/// Saving less than this is not worth a second file.
const WORTHWHILE: f64 = 0.97;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    Small,
    #[default]
    Balanced,
    Sharp,
}

impl Level {
    fn quality(self) -> Quality {
        match self {
            Self::Small => Quality { dots_per_inch: 100.0, jpeg: 55 },
            Self::Balanced => Quality { dots_per_inch: 150.0, jpeg: 72 },
            Self::Sharp => Quality { dots_per_inch: 220.0, jpeg: 84 },
        }
    }
}

/// How small the new file should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Level(Level),
    /// The most bytes for every page, with pictures as sharp as that allows.
    PerPage(u64),
}

impl From<Level> for Goal {
    fn from(level: Level) -> Self {
        Self::Level(level)
    }
}

#[derive(Debug)]
pub struct CompressReport {
    /// Size of the original and of the new file, in bytes.
    pub before: u64,
    pub after: u64,
    /// Size of the largest page, if there was a limit for it.
    pub largest_page: Option<u64>,
    pub warnings: Vec<String>,
}

/// Saves a smaller copy of `input` at `output`, or nothing if it would not get smaller.
pub fn compress(
    input: &Path,
    goal: Goal,
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<CompressReport, PdfError> {
    check_output_is_not_an_input(&[PathBuf::from(input)], output)?;
    let file = file_name(input);
    let mut doc = load(input)?;
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    if pages.is_empty() {
        return Err(PdfError::NoPages { file });
    }
    let mut warnings = Vec::new();
    add_opening_warnings(&doc, &pages, &file, &mut warnings);
    add_signature_warning(&doc, &file, &mut warnings);
    let before = fs::metadata(input)
        .map_err(|source| PdfError::Unreadable { file: file.clone(), source: source.into() })?
        .len();

    let pictures = picture_sizes(&doc, progress)?;
    let (data, pages) = match goal {
        Goal::Level(level) => {
            doc.objects.extend(shrink_all(&doc, &pictures, level.quality(), progress)?);
            pack(&mut doc);
            (write(&mut doc, output)?, None)
        }
        Goal::PerPage(limit) => {
            let parts = PageParts::find(&doc, &pages, progress)?;
            let sizes_before = parts.sizes(&doc, before);
            pack(&mut doc);
            let data = write(&mut doc, output)?;
            let sizes = parts.sizes(&doc, data.len() as u64);
            let smaller = pictures_within(&doc, &parts, &sizes, &pictures, limit, progress)?;
            doc.objects.extend(smaller);
            let data = write(&mut doc, output)?;
            let sizes = parts.sizes(&doc, data.len() as u64);
            (data, Some(LimitedPages { limit, sizes_before, sizes }))
        }
    };
    progress.check()?;
    let after = data.len() as u64;
    let is_worthwhile = after as f64 <= before as f64 * WORTHWHILE;
    if !is_worthwhile && !pages.as_ref().is_some_and(LimitedPages::are_brought_within) {
        let was_within = pages.is_some_and(|pages| pages.were_within());
        return Err(if was_within {
            PdfError::WithinLimit { file }
        } else {
            PdfError::AlreadySmall { file }
        });
    }
    warnings.extend(pages.as_ref().and_then(LimitedPages::warning));
    save_file(output, if_taken, |writer| writer.write_all(&data))?;
    let largest_page = pages.and_then(|pages| pages.sizes.into_iter().max());
    Ok(CompressReport { before, after, largest_page, warnings })
}

/// The size of each page of a file that has a limit for them.
struct LimitedPages {
    limit: u64,
    sizes_before: Vec<u64>,
    sizes: Vec<u64>,
}

impl LimitedPages {
    fn were_within(&self) -> bool {
        self.sizes_before.iter().all(|size| *size <= self.limit)
    }

    /// Whether every page is within the limit now, and was not before.
    fn are_brought_within(&self) -> bool {
        !self.were_within() && self.sizes.iter().all(|size| *size <= self.limit)
    }

    fn warning(&self) -> Option<String> {
        let too_large = || self.sizes.iter().zip(1..).filter(|(size, _)| **size > self.limit);
        let (size, page) = too_large().max_by_key(|(size, _)| **size)?;
        let (size, limit) = (size_text(*size), size_text(self.limit));
        Some(match too_large().count() {
            1 => format!(
                "Page {page} still takes {size}, more than the {limit} you chose. It can't get smaller."
            ),
            count => format!(
                "{count} pages still take more than the {limit} you chose, up to {size} for page {page}. They can't get smaller."
            ),
        })
    }
}

/// The pictures that are worth replacing, made smaller.
fn shrink_all(
    doc: &Document,
    pictures: &HashMap<ObjectId, Size>,
    quality: Quality,
    progress: &Progress,
) -> Result<HashMap<ObjectId, Object>, PdfError> {
    progress.begin(pictures.len());
    let large = LargeWork::default();
    let make_smaller = |(id, size): (&ObjectId, &Size)| {
        progress.check()?;
        let picture = doc.get_object(*id).and_then(Object::as_stream).ok();
        let smaller = picture.and_then(|picture| shrink(doc, picture, *size, quality, &large));
        progress.step()?;
        Ok(smaller.map(|smaller| (*id, Object::Stream(smaller))))
    };
    on_all_cores(|| pictures.par_iter().filter_map(|picture| make_smaller(picture).transpose()).collect())
}

/// Packs everything but the pictures tighter.
fn pack(doc: &mut Document) {
    doc.prune_objects();
    doc.compress();
}

fn write(doc: &mut Document, output: &Path) -> Result<Vec<u8>, PdfError> {
    let mut data = Vec::new();
    doc.save_modern(&mut data).map_err(|error| PdfError::saving(output, error))?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_largest_page_that_is_over_the_limit() {
        let warning = |sizes: &[u64]| {
            let sizes = sizes.iter().map(|size| size * 1024).collect();
            LimitedPages { limit: 50 * 1024, sizes_before: Vec::new(), sizes }.warning()
        };

        assert_eq!(warning(&[50, 3]), None);
        assert!(warning(&[50, 51]).unwrap().starts_with("Page 2 still takes 51 KB, more than the 50 KB"));
        assert!(
            warning(&[60, 9, 70])
                .unwrap()
                .starts_with("2 pages still take more than the 50 KB you chose, up to 70 KB for page 3.")
        );
    }
}
