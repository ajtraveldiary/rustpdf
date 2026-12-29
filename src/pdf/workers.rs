//! Threads that share the work of one job.

use std::sync::{Mutex, MutexGuard, PoisonError};

use rayon::ThreadPoolBuilder;

/// Generous, because deeply nested PDFs are read by recursion.
pub const STACK_BYTES: usize = 32 * 1024 * 1024;

/// Runs `work` so that the parallel iterators in it use every core.
pub fn on_all_cores<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    match ThreadPoolBuilder::new().stack_size(STACK_BYTES).build() {
        Ok(pool) => pool.install(work),
        // Without threads of our own it still works, on the shared ones.
        Err(_) => work(),
    }
}

/// Lets large pictures through one at a time, because several at once could use up the memory.
#[derive(Default)]
pub struct LargeWork(Mutex<()>);

impl LargeWork {
    /// More than a page at 300 dots per inch.
    const LARGE_BYTES: usize = 60_000_000;

    /// Keep what this returns until the work is done.
    pub fn wait_turn(&self, bytes: usize) -> Option<MutexGuard<'_, ()>> {
        // It guards no data, so it does not matter whether other work panicked.
        (bytes > Self::LARGE_BYTES).then(|| self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}
