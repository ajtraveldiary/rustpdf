//! Makes a PDF smaller: pictures lose detail that can hardly be seen, and the rest is packed tighter.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use lopdf::{Object, ObjectId, Stream};
use rayon::prelude::*;

use super::shrink::{Quality, shrink};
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

#[derive(Debug)]
pub struct CompressReport {
    /// Size of the original and of the new file, in bytes.
    pub before: u64,
    pub after: u64,
    pub warnings: Vec<String>,
}

/// Saves a smaller copy of `input` at `output`, or nothing if it would not get smaller.
pub fn compress(
    input: &Path,
    level: Level,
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

    let sizes = picture_sizes(&doc, progress)?;
    let pictures: Vec<(ObjectId, Size)> = sizes.into_iter().collect();
    progress.begin(pictures.len());
    let large = LargeWork::default();
    let make_smaller = |(id, size): &(ObjectId, Size)| {
        progress.check()?;
        let picture = doc.get_object(*id).and_then(Object::as_stream).ok();
        let smaller = picture.and_then(|picture| shrink(&doc, picture, *size, level.quality(), &large));
        progress.step()?;
        Ok(smaller.map(|smaller| (*id, smaller)))
    };
    let smaller: HashMap<ObjectId, Stream> = on_all_cores(|| {
        pictures
            .par_iter()
            .filter_map(|picture| make_smaller(picture).transpose())
            .collect::<Result<_, PdfError>>()
    })?;
    doc.objects.extend(smaller.into_iter().map(|(id, picture)| (id, Object::Stream(picture))));

    doc.prune_objects();
    doc.compress();
    let mut data = Vec::new();
    doc.save_modern(&mut data).map_err(|error| PdfError::saving(output, error))?;
    progress.check()?;
    let before = fs::metadata(input)
        .map_err(|source| PdfError::Unreadable { file: file.clone(), source: source.into() })?;
    let (before, after) = (before.len(), data.len() as u64);
    if after as f64 > before as f64 * WORTHWHILE {
        return Err(PdfError::AlreadySmall { file });
    }
    save_file(output, if_taken, |writer| writer.write_all(&data))?;
    Ok(CompressReport { before, after, warnings })
}
