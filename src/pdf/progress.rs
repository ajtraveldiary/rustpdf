//! How far a long job is, and whether it should stop. Shared between the job and the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use super::PdfError;

#[derive(Default)]
pub struct Progress {
    done: AtomicUsize,
    total: AtomicUsize,
    cancelled: Arc<AtomicBool>,
}

impl Progress {
    /// Says how many steps there will be.
    pub fn begin(&self, total: usize) {
        self.done.store(0, Relaxed);
        self.total.store(total, Relaxed);
    }

    /// Counts one finished step. Fails once the user has cancelled, so that `?` stops the job.
    pub fn step(&self) -> Result<(), PdfError> {
        self.done.fetch_add(1, Relaxed);
        self.check()
    }

    pub fn check(&self) -> Result<(), PdfError> {
        if self.cancelled.load(Relaxed) { Err(PdfError::Cancelled) } else { Ok(()) }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    /// For a part of the job whose own steps should not be shown. It stops together with the rest.
    pub fn uncounted(&self) -> Self {
        Self { cancelled: self.cancelled.clone(), ..Self::default() }
    }

    /// Steps done and steps in all, for a job that counts them.
    pub fn counts(&self) -> Option<(usize, usize)> {
        let total = self.total.load(Relaxed);
        (total > 0).then(|| (self.done.load(Relaxed).min(total), total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_job_stops_at_its_next_step() {
        let progress = Progress::default();
        assert_eq!(progress.counts(), None);
        progress.begin(3);
        assert!(progress.step().is_ok());

        progress.cancel();

        assert!(matches!(progress.step(), Err(PdfError::Cancelled)));
        assert_eq!(progress.counts(), Some((2, 3)));
    }

    #[test]
    fn an_uncounted_part_stops_with_the_job_and_leaves_its_count_alone() {
        let progress = Progress::default();
        progress.begin(3);
        let part = progress.uncounted();
        part.begin(50);
        assert!(part.step().is_ok());
        assert_eq!(progress.counts(), Some((0, 3)));

        progress.cancel();

        assert!(matches!(part.step(), Err(PdfError::Cancelled)));
    }
}
