//! A merge running on another thread, so the window keeps responding.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use eframe::egui;

use crate::tools::merge_pdf::{IfTaken, MergeReport, merge_files};

pub struct Saved {
    pub path: PathBuf,
    /// How many PDFs went into it.
    pub file_count: usize,
    pub report: MergeReport,
}

pub struct MergeJob {
    answer: Receiver<Result<Saved, String>>,
}

impl MergeJob {
    pub fn start(ctx: egui::Context, files: Vec<PathBuf>, output: PathBuf, if_taken: IfTaken) -> Self {
        let (sender, answer) = channel();
        thread::spawn(move || {
            // Wakes the window when this thread ends, even if the merge panics.
            let _wake = RepaintOnDrop(ctx);
            let result = merge_files(&files, &output, if_taken)
                .map(|report| Saved { path: output, file_count: files.len(), report })
                .map_err(|error| error.to_string());
            // Sending only fails when the window has been closed, and then nobody is waiting.
            let _ = sender.send(result);
        });
        Self { answer }
    }

    /// The result, once there is one.
    pub fn result(&self) -> Option<Result<Saved, String>> {
        match self.answer.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("The merge stopped unexpectedly. One of the PDFs may be damaged.".to_string()))
            }
        }
    }
}

struct RepaintOnDrop(egui::Context);

impl Drop for RepaintOnDrop {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_a_merge_that_stopped_without_an_answer() {
        let (sender, answer) = channel();
        let job = MergeJob { answer };
        assert!(job.result().is_none(), "still running");

        drop(sender);

        assert!(matches!(job.result(), Some(Err(_))));
    }
}
