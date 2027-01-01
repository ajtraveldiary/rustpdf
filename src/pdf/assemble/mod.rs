//! Makes new PDFs from pages of others and from scanned pages, in any order. Pages are copied, never redrawn.

mod scan;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lopdf::{Document, ObjectId};

use self::scan::add_scan;
use super::merger::Merger;
use super::output::file_name;
use super::source::{Source, add_loss_warnings, add_signature_warning};
use super::{
    IfTaken, PageChoice, PdfError, Progress, Taker, Turn, check_output_is_not_an_input,
    may_hold_more_warning, save_folder, save_pdf,
};
use crate::scanner::ScannedPage;

/// Leaves room for the numbers in a file name, which Windows limits to 255.
const MAX_TITLE: usize = 120;

/// What goes in the new PDF, one after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Scan {
        page: ScannedPage,
        turn: Turn,
    },
    /// One page of the PDF at this place among the files. No page may be used twice.
    Page {
        file: usize,
        choice: PageChoice,
    },
    /// All pages of the PDF at this place among the files.
    Whole {
        file: usize,
    },
}

#[derive(Debug)]
pub struct Assembled {
    pub file_count: usize,
    pub page_count: usize,
    /// Things the user should know about that did not stop the work.
    pub warnings: Vec<String>,
}

/// Puts `parts` in a new PDF at `output`.
pub fn assemble(
    files: &[PathBuf],
    parts: &[Part],
    output: &Path,
    if_taken: IfTaken,
    progress: &Progress,
) -> Result<Assembled, PdfError> {
    check(files, parts, output)?;
    let scans = parts.iter().filter(|part| matches!(part, Part::Scan { .. })).count();
    progress.begin(files.len() + scans);
    let from_one = files.len() == 1 && scans == 0;
    // Opens one file at a time, because a PDF can be very large.
    let take = |file: usize, warnings: &mut Vec<String>| {
        progress.check()?;
        let source = Source::open(&files[file], warnings)?;
        let count = source.doc.page_iter().count();
        let choices = choices_from(parts, file, count, &source.file)?;
        if from_one {
            add_signature_warning(&source.doc, &source.file, warnings);
        }
        let is_complete = choices.len() == count;
        if !(from_one && is_complete) {
            add_loss_warnings(&source.doc, &source.file, warnings);
        }
        // A merge needs no copy of a file that stays as it is.
        let is_untouched = is_complete && in_original_order(&choices);
        let source = if is_untouched && !from_one {
            source
        } else {
            let doc = take_pages(&Taker::new(&source.doc), &source.file, &choices, warnings);
            Source { doc, ..source }
        };
        progress.step()?;
        Ok(source)
    };
    let mut warnings = Vec::new();
    let mut doc = combine(parts, from_one, take, &mut warnings, progress)?;
    let page_count = doc.page_iter().count();
    save_pdf(&mut doc, output, if_taken)?;
    Ok(Assembled { file_count: 1, page_count, warnings })
}

/// Puts every `size` pages of `parts` in a PDF of their own, all in the new folder `output`.
pub fn assemble_every(
    files: &[PathBuf],
    parts: &[Part],
    size: usize,
    output: &Path,
    progress: &Progress,
) -> Result<Assembled, PdfError> {
    check(files, parts, output)?;
    let mut warnings = Vec::new();
    let sources = open_all(files, &mut warnings, progress)?;
    let pages = one_by_one(parts, &sources)?;
    for source in &sources {
        add_loss_warnings(&source.doc, &source.file, &mut warnings);
        add_signature_warning(&source.doc, &source.file, &mut warnings);
    }

    let takers: Vec<Taker> = sources.iter().map(|source| Taker::new(&source.doc)).collect();
    let chunks: Vec<&[Part]> = pages.chunks(size.max(1)).collect();
    let names = part_names(&chunks, &sources, output);
    progress.begin(chunks.len());
    save_folder(output, |folder| {
        for (chunk, name) in chunks.iter().zip(&names) {
            let take = |file: usize, warnings: &mut Vec<String>| {
                let Source { file: name, title, doc } = &sources[file];
                let choices = choices_from(chunk, file, doc.page_iter().count(), name)?;
                let doc = take_pages(&takers[file], name, &choices, warnings);
                Ok(Source { file: name.clone(), title: title.clone(), doc })
            };
            let from_one = sources.len() == 1;
            let mut doc = combine(chunk, from_one, take, &mut warnings, &progress.uncounted())?;
            save_pdf(&mut doc, &folder.join(name), IfTaken::Refuse)?;
            progress.step()?;
        }
        Ok(())
    })?;
    Ok(Assembled { file_count: chunks.len(), page_count: pages.len(), warnings: without_repeats(warnings) })
}

fn check(files: &[PathBuf], parts: &[Part], output: &Path) -> Result<(), PdfError> {
    if parts.is_empty() {
        return Err(PdfError::NoPagesChosen);
    }
    check_output_is_not_an_input(files, output)
}

fn open_all(
    files: &[PathBuf],
    warnings: &mut Vec<String>,
    progress: &Progress,
) -> Result<Vec<Source>, PdfError> {
    let open = |path: &PathBuf| {
        progress.check()?;
        Source::open(path, warnings)
    };
    files.iter().map(open).collect()
}

/// The pages that `parts` take from a file, which has `count` pages and is called `name`.
fn choices_from(parts: &[Part], file: usize, count: usize, name: &str) -> Result<Vec<PageChoice>, PdfError> {
    let mut choices = Vec::new();
    for part in parts {
        match part {
            Part::Page { file: from, choice } if *from == file => {
                if choice.page >= count {
                    return Err(PdfError::PagesDiffer { file: name.to_string() });
                }
                choices.push(*choice);
            }
            Part::Whole { file: from } if *from == file => {
                choices.extend((0..count).map(|page| PageChoice { page, turn: Turn::default() }));
            }
            _ => {}
        }
    }
    Ok(choices)
}

/// The same pages, with each whole file as its pages.
fn one_by_one(parts: &[Part], sources: &[Source]) -> Result<Vec<Part>, PdfError> {
    let counts: Vec<usize> = sources.iter().map(|source| source.doc.page_iter().count()).collect();
    let mut pages = Vec::new();
    for part in parts {
        match part {
            Part::Scan { .. } => pages.push(part.clone()),
            Part::Page { file, .. } | Part::Whole { file } => {
                let part = std::slice::from_ref(part);
                let choices = choices_from(part, *file, counts[*file], &sources[*file].file)?;
                pages.extend(choices.into_iter().map(|choice| Part::Page { file: *file, choice }));
            }
        }
    }
    Ok(pages)
}

fn in_original_order(choices: &[PageChoice]) -> bool {
    let as_before =
        |(page, choice): (usize, &PageChoice)| *choice == PageChoice { page, turn: Turn::default() };
    choices.iter().enumerate().all(as_before)
}

fn take_pages(taker: &Taker, file: &str, choices: &[PageChoice], warnings: &mut Vec<String>) -> Document {
    let taken = taker.take(choices);
    if taken.may_hold_more {
        warnings.push(may_hold_more_warning(file));
    }
    taken.doc
}

/// Makes one PDF. `take` gives the pages of a file that are in `parts`, and nothing else of it. With
/// `from_one`, they all come from a single file. That doesn't need the merger, which can't keep everything
/// that belongs to a document.
fn combine(
    parts: &[Part],
    from_one: bool,
    mut take: impl FnMut(usize, &mut Vec<String>) -> Result<Source, PdfError>,
    warnings: &mut Vec<String>,
    progress: &Progress,
) -> Result<Document, PdfError> {
    if from_one {
        return Ok(take(0, warnings)?.doc);
    }
    let mut merger = Merger::new();
    let mut taken = BTreeMap::new();
    for part in parts {
        if let Part::Page { file, .. } | Part::Whole { file } = part
            && !taken.contains_key(file)
        {
            let source = take(*file, warnings)?;
            taken.insert(*file, merger.add(source, warnings).into_iter());
        }
    }
    let mut ids: Vec<ObjectId> = Vec::new();
    for part in parts {
        match part {
            Part::Scan { page, turn } => {
                progress.check()?;
                ids.push(add_scan(&mut merger, page, *turn)?);
                progress.step()?;
            }
            Part::Page { file, .. } => ids.extend(taken.get_mut(file).and_then(Iterator::next)),
            Part::Whole { file } => ids.extend(taken.get_mut(file).into_iter().flatten()),
        }
    }
    Ok(merger.finish(ids))
}

/// Says which pages are in each part, if they are still numbered as in their PDF. Otherwise the parts are
/// numbered themselves.
fn part_names(chunks: &[&[Part]], sources: &[Source], output: &Path) -> Vec<String> {
    let short = |title: &str| title.chars().take(MAX_TITLE).collect::<String>();
    let choice = |part: &Part| match part {
        Part::Page { choice, .. } => Some(*choice),
        _ => None,
    };
    let choices: Option<Vec<PageChoice>> = chunks.iter().flat_map(|chunk| chunk.iter()).map(choice).collect();
    if let ([source], Some(choices)) = (sources, choices)
        && in_original_order(&choices)
    {
        let title = short(&source.title);
        let mut end = 0;
        let name = |chunk: &&[Part]| {
            let start = end + 1;
            end += chunk.len();
            match chunk.len() {
                1 => format!("{title}, page {end}.pdf"),
                _ => format!("{title}, pages {start}-{end}.pdf"),
            }
        };
        return chunks.iter().map(name).collect();
    }
    let title = short(&file_name(output));
    // With zeros in front, so that every program lists them in order.
    let width = chunks.len().to_string().len();
    (1..=chunks.len()).map(|number| format!("{title}, part {number:0width$}.pdf")).collect()
}

/// Every part of a split has the same to say about the PDF that it came from.
fn without_repeats(warnings: Vec<String>) -> Vec<String> {
    warnings.into_iter().fold(Vec::new(), |mut kept, warning| {
        if !kept.contains(&warning) {
            kept.push(warning);
        }
        kept
    })
}
