//! Finds the sharpest pictures that keep every page within a limit.

use std::collections::{HashMap, HashSet};

use lopdf::{Document, Object, ObjectId};
use rayon::prelude::*;

use super::pages::PageParts;
use super::shrink::{Quality, shrink};
use super::uses::Size;
use crate::pdf::workers::{LargeWork, on_all_cores};
use crate::pdf::{PdfError, Progress};

/// Text in scans can't be read with less than this.
const LEAST_QUALITY: Quality = Quality { dots_per_inch: 72.0, jpeg: 35 };
const MOST_QUALITY: Quality = Quality { dots_per_inch: 300.0, jpeg: 90 };
/// One less than a power of two, so that halving them always takes the same number of attempts.
const QUALITY_STEPS: u32 = (1 << ATTEMPTS) - 1;
const ATTEMPTS: usize = 5;
/// The step above all others, at which a picture stays as it is.
const UNTOUCHED: u32 = QUALITY_STEPS;
/// The description of a new picture can be a little longer than that of the old one.
const DESCRIPTION_BYTES: u64 = 64;

/// A picture, and a step of quality to try it at.
type Attempt = (ObjectId, u32);

/// New versions of the pictures that have to change. `sizes` has the size of each page as it is now.
///
/// Pages that can't be kept within `limit` get the smallest pictures there are.
pub fn pictures_within(
    doc: &Document,
    parts: &PageParts,
    sizes: &[u64],
    pictures: &HashMap<ObjectId, Size>,
    limit: u64,
    progress: &Progress,
) -> Result<HashMap<ObjectId, Object>, PdfError> {
    let pages: Vec<Page> = parts
        .pages()
        .iter()
        .zip(sizes)
        .map(|(streams, size)| Page::new(doc, streams, *size, pictures))
        .collect();
    let changing: HashSet<ObjectId> =
        pages.iter().filter(|page| page.size > limit).flat_map(|page| page.pictures.clone()).collect();
    // Once more at the end, to make the pictures that were chosen.
    progress.begin(changing.len() * (ATTEMPTS + 1));
    let mut trials = Trials { doc, pictures, progress, sizes: HashMap::new() };

    let steps = sharpest_steps(&pages, limit, &mut trials)?;
    let mut chosen: HashMap<ObjectId, u32> = HashMap::new();
    for (page, step) in pages.iter().zip(steps) {
        for id in &page.pictures {
            let lowest = chosen.entry(*id).or_insert(step);
            *lowest = step.min(*lowest);
        }
    }
    lower_until_all_fit(&pages, limit, &mut chosen, &mut trials)?;
    let chosen: Vec<Attempt> = chosen.into_iter().filter(|(_, step)| *step < UNTOUCHED).collect();
    let made = trials.make(&chosen)?;
    Ok(made.into_iter().filter_map(|((id, _), picture)| Some((id, picture?))).collect())
}

/// Searches for all pages at once, each on its own.
fn sharpest_steps(pages: &[Page], limit: u64, trials: &mut Trials) -> Result<Vec<u32>, PdfError> {
    // Steps from the first up to but not including the second may still turn out to be the sharpest that fits.
    let mut ranges: Vec<(u32, u32)> = pages
        .iter()
        .map(|page| if page.size <= limit { (UNTOUCHED + 1, UNTOUCHED + 1) } else { (0, QUALITY_STEPS) })
        .collect();
    for _ in 0..ATTEMPTS {
        let middle = |(low, high): (u32, u32)| (low < high).then(|| low + (high - low) / 2);
        let open = || pages.iter().zip(&ranges).filter_map(|(page, range)| Some((page, middle(*range)?)));
        trials.run(open().flat_map(|(page, step)| page.pictures.iter().map(move |id| (*id, step))))?;
        ranges = pages
            .iter()
            .zip(ranges)
            .map(|(page, (low, high))| match middle((low, high)) {
                Some(step) if page.size_with(trials, |_| step) <= limit => (step + 1, high),
                Some(step) => (low, step),
                None => (low, high),
            })
            .collect();
    }
    Ok(ranges.into_iter().map(|(low, _)| low.saturating_sub(1)).collect())
}

/// A picture on several pages gets the lowest step of them. Now and then that makes it larger instead of
/// smaller, because of how it was stored, so this makes sure of the pages it is on.
fn lower_until_all_fit(
    pages: &[Page],
    limit: u64,
    chosen: &mut HashMap<ObjectId, u32>,
    trials: &mut Trials,
) -> Result<(), PdfError> {
    loop {
        trials.run(chosen.iter().map(|(id, step)| (*id, *step)))?;
        let too_large = pages.iter().filter(|page| page.size_with(trials, |id| chosen[&id]) > limit);
        let lower: HashSet<ObjectId> =
            too_large.flat_map(|page| &page.pictures).copied().filter(|id| chosen[id] > 0).collect();
        if lower.is_empty() {
            return Ok(());
        }
        for id in lower {
            chosen.entry(id).and_modify(|step| *step -= 1);
        }
    }
}

struct Page {
    size: u64,
    /// What can't be made smaller, because it is not a picture or one of an unusual kind.
    fixed: u64,
    pictures: Vec<ObjectId>,
}

impl Page {
    fn new(
        doc: &Document,
        streams: &HashSet<ObjectId>,
        size: u64,
        pictures: &HashMap<ObjectId, Size>,
    ) -> Self {
        let pictures: Vec<ObjectId> =
            streams.iter().filter(|id| pictures.contains_key(id)).copied().collect();
        let in_pictures: u64 = pictures.iter().map(|id| stored_size(doc, *id)).sum();
        Self { size, fixed: size.saturating_sub(in_pictures), pictures }
    }

    fn size_with(&self, trials: &Trials, step: impl Fn(ObjectId) -> u32) -> u64 {
        self.fixed + self.pictures.iter().map(|id| trials.size((*id, step(*id)))).sum::<u64>()
    }
}

/// How large pictures become at the steps tried so far.
struct Trials<'a> {
    doc: &'a Document,
    pictures: &'a HashMap<ObjectId, Size>,
    progress: &'a Progress,
    sizes: HashMap<Attempt, u64>,
}

impl Trials<'_> {
    fn size(&self, attempt: Attempt) -> u64 {
        self.sizes.get(&attempt).copied().unwrap_or_else(|| stored_size(self.doc, attempt.0))
    }

    /// Tries what was not tried before. Only the sizes are kept, because the pictures may not fit in memory.
    fn run(&mut self, attempts: impl Iterator<Item = Attempt>) -> Result<(), PdfError> {
        let is_new = |attempt: &Attempt| attempt.1 < UNTOUCHED && !self.sizes.contains_key(attempt);
        let new: HashSet<Attempt> = attempts.filter(is_new).collect();
        let new: Vec<Attempt> = new.into_iter().collect();
        let sizes: Vec<(Attempt, u64)> = self.each(&new, |attempt, picture| {
            let smaller = picture.map(|picture| picture.content.len() as u64 + DESCRIPTION_BYTES);
            (attempt, smaller.unwrap_or_else(|| stored_size(self.doc, attempt.0)))
        })?;
        self.sizes.extend(sizes);
        Ok(())
    }

    /// The pictures themselves, or `None` for those that are best left as they are.
    fn make(&self, attempts: &[Attempt]) -> Result<Vec<(Attempt, Option<Object>)>, PdfError> {
        self.each(attempts, |attempt, picture| (attempt, picture.map(Object::Stream)))
    }

    fn each<T: Send>(
        &self,
        attempts: &[Attempt],
        result: impl Fn(Attempt, Option<lopdf::Stream>) -> T + Sync,
    ) -> Result<Vec<T>, PdfError> {
        let large = LargeWork::default();
        let attempt = |attempt: &Attempt| {
            self.progress.check()?;
            let (id, step) = *attempt;
            let picture = self.doc.get_object(id).and_then(Object::as_stream).ok();
            let smaller = picture
                .and_then(|picture| shrink(self.doc, picture, self.pictures[&id], quality_at(step), &large));
            self.progress.step()?;
            Ok(result(*attempt, smaller))
        };
        on_all_cores(|| attempts.par_iter().map(attempt).collect())
    }
}

fn stored_size(doc: &Document, id: ObjectId) -> u64 {
    doc.get_object(id).and_then(Object::as_stream).map_or(0, |stream| stream.content.len() as u64)
}

/// From the least detail that is still of use, at step zero, to more than most screens and printers show.
fn quality_at(step: u32) -> Quality {
    let share = step as f32 / (QUALITY_STEPS - 1) as f32;
    let (least, most) = (LEAST_QUALITY, MOST_QUALITY);
    let jpeg = f32::from(least.jpeg) + share * f32::from(most.jpeg - least.jpeg);
    Quality {
        // Each step makes a picture larger by about the same share.
        dots_per_inch: least.dots_per_inch * (most.dots_per_inch / least.dots_per_inch).powf(share),
        jpeg: jpeg.round() as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_adds_detail() {
        let steps: Vec<Quality> = (0..QUALITY_STEPS).map(quality_at).collect();

        assert!(steps.is_sorted_by(|a, b| a.dots_per_inch < b.dots_per_inch && a.jpeg < b.jpeg));
        assert_eq!((steps[0].dots_per_inch, steps[0].jpeg), (72.0, 35));
        assert_eq!(steps.last().unwrap().jpeg, 90);
    }
}
