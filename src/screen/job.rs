//! Work running on another thread, so the window keeps responding.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::{self, JoinHandle};

use eframe::egui;

use crate::pdf::workers::STACK_BYTES;
use crate::pdf::{IfTaken, PdfError, Progress};
use crate::tools::compress_pdf::Level;

/// What there is to say about a file or folder that was made.
#[derive(Debug, Default)]
pub struct Done {
    /// What it was made from, for the list on Home.
    pub summary: String,
    /// Something good to know, such as how much smaller it is.
    pub note: Option<String>,
    /// Things the user should know about that did not stop the work.
    pub warnings: Vec<String>,
}

/// Makes the output at the given path.
pub type Work = Box<dyn FnOnce(&Path, IfTaken, &Progress) -> Result<Done, PdfError> + Send>;

/// Where the output goes, as decided in the save panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub output: PathBuf,
    pub if_taken: IfTaken,
    /// How far to compress it, or `None` to keep its full quality.
    pub level: Option<Level>,
}

pub struct Saved {
    pub path: PathBuf,
    pub done: Done,
}

/// Why there is no output. `None` means the user stopped it.
type Failure = Option<String>;

pub struct Job {
    answer: Receiver<Result<Saved, Failure>>,
    pub progress: Arc<Progress>,
    worker: Option<JoinHandle<()>>,
}

impl Job {
    pub fn start(ctx: egui::Context, order: Order, work: Work) -> Self {
        let (sender, answer) = channel();
        let progress = Arc::new(Progress::default());
        let for_worker = progress.clone();
        let run = move || {
            // Wakes the window when this thread ends, even if the work panics.
            let _wake = RepaintOnDrop(ctx);
            let result = work(&order.output, order.if_taken, &for_worker)
                .map(|done| Saved { path: order.output, done })
                .map_err(|error| (!matches!(error, PdfError::Cancelled)).then(|| error.to_string()));
            // Sending only fails when the window has been closed, and then nobody is waiting.
            let _ = sender.send(result);
        };
        let worker = thread::Builder::new().name("job".into()).stack_size(STACK_BYTES).spawn(run);
        if let Err(error) = &worker {
            // The sender is gone with the closure, so the job reports that it stopped.
            eprintln!("could not start a job: {error}");
        }
        Self { answer, progress, worker: worker.ok() }
    }

    /// The result, once there is one.
    pub fn result(&self) -> Option<Result<Saved, Failure>> {
        match self.answer.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(Some("This stopped unexpectedly. One of the files may be damaged.".to_string())))
            }
        }
    }
}

/// When the window closes, a job may still be busy. It is stopped and gets to clean up, so that no half
/// of a file and no picture of a page stays behind.
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.cancel();
        if let Some(worker) = self.worker.take() {
            // A panic was already reported by `result`.
            let _ = worker.join();
        }
    }
}

/// Wakes the window when a thread ends, however that happens.
pub struct RepaintOnDrop(pub egui::Context);

impl Drop for RepaintOnDrop {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_work_that_stopped_without_an_answer() {
        let (sender, answer) = channel();
        let job = Job { answer, progress: Arc::default(), worker: None };
        assert!(job.result().is_none(), "still running");

        drop(sender);

        assert!(matches!(job.result(), Some(Err(Some(_)))));
    }
    #[test]
    fn closing_waits_until_the_work_has_cleaned_up() {
        let dir = tempfile::TempDir::new().unwrap();
        let output = dir.path().join("parts");
        let (started, has_started) = channel();
        let work: Work = Box::new(move |output, _, progress| {
            crate::pdf::save_folder(output, |folder| {
                std::fs::write(folder.join("half"), "half").unwrap();
                started.send(()).unwrap();
                loop {
                    progress.check()?;
                    thread::sleep(std::time::Duration::from_millis(5));
                }
            })
        });
        let order = Order { output, if_taken: IfTaken::Refuse, level: None };
        let job = Job::start(egui::Context::default(), order, work);
        has_started.recv().unwrap();

        drop(job);

        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
