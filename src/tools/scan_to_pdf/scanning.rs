//! Talking to scanners on other threads, because they can take long to answer.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::scanner::{
    Deliver, PaperSource, ScanError, ScannedPage, Scanner, Scanners, Settings, White, save_page,
};

/// Enough to finish a page at the highest resolution.
const TIME_TO_STOP: Duration = Duration::from_secs(60);

/// Something that a scanner was asked.
#[derive(Default)]
pub enum Answer<T> {
    #[default]
    NotAsked,
    Waiting(Receiver<Result<T, ScanError>>),
    Known(T),
    Failed(String),
}

impl<T: Send + 'static> Answer<T> {
    pub fn ask(
        ctx: &egui::Context,
        question: impl FnOnce() -> Result<T, ScanError> + Send + 'static,
    ) -> Self {
        let (sender, answer) = channel();
        let ctx = ctx.clone();
        in_background(move || {
            // Nobody is waiting any more if another question was asked since.
            let _ = sender.send(question());
            drop(sender);
            ctx.request_repaint();
        });
        Self::Waiting(answer)
    }

    /// Takes in the answer. Returns whether it just came.
    pub fn update(&mut self) -> bool {
        let Self::Waiting(answer) = self else {
            return false;
        };
        *self = match answer.try_recv() {
            Ok(Ok(answer)) => Self::Known(answer),
            Ok(Err(error)) => Self::Failed(error.to_string()),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Self::Failed(ScanError::Offline.to_string()),
        };
        true
    }

    pub fn known(&self) -> Option<&T> {
        if let Self::Known(answer) = self { Some(answer) } else { None }
    }
}

enum Event {
    Page(ScannedPage),
    Finished(Result<(), ScanError>),
}

/// What has happened since the last look.
#[derive(Default)]
pub struct News {
    pub pages: Vec<ScannedPage>,
    /// Set once the scan is over, with the reason if it did not go well.
    pub finished: Option<Result<(), String>>,
}

/// A scan that is going on. Dropping it stops the scanner, without waiting for it.
pub struct ScanJob {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    stopped_at: Option<Instant>,
}

/// Where scanned pages go, and the number of the first.
pub struct Storage {
    /// It is made when the scan starts. No other scan may use it.
    pub folder: PathBuf,
    pub first_number: usize,
}

impl ScanJob {
    pub fn start(
        ctx: &egui::Context,
        scanners: Arc<dyn Scanners>,
        scanner: Scanner,
        settings: Settings,
        white: Option<White>,
        storage: Storage,
    ) -> Self {
        let (sender, events) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (ctx, stop_scanner) = (ctx.clone(), stop.clone());
        in_background(move || {
            let result = fs::create_dir_all(&storage.folder).map_err(ScanError::Store).and_then(|()| {
                let deliver = storing(settings, white, storage, sender.clone(), ctx.clone());
                scanners.scan(&scanner, settings, &stop_scanner, deliver)
            });
            // Sending only fails when the scan was stopped, and then nobody is waiting.
            let _ = sender.send(Event::Finished(result));
            ctx.request_repaint();
        });
        Self { events, stop, stopped_at: None }
    }

    /// Asks the scanner to stop. The pages that it already has still come.
    pub fn stop(&mut self) {
        self.stop.store(true, Relaxed);
        self.stopped_at.get_or_insert_with(Instant::now);
    }

    pub fn is_stopping(&self) -> bool {
        self.stopped_at.is_some()
    }

    /// Whether the scanner has not even reacted to being stopped.
    pub fn is_stuck(&self) -> bool {
        has_waited_too_long(self.stopped_at)
    }

    pub fn news(&self) -> News {
        let mut news = News::default();
        loop {
            match self.events.try_recv() {
                Ok(Event::Page(page)) => news.pages.push(page),
                Ok(Event::Finished(result)) => {
                    news.finished = Some(result.map_err(|error| error.to_string()));
                    return news;
                }
                Err(TryRecvError::Empty) => return news,
                Err(TryRecvError::Disconnected) => {
                    news.finished = Some(Err(ScanError::NoPage.to_string()));
                    return news;
                }
            }
        }
    }
}

impl Drop for ScanJob {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

fn has_waited_too_long(stopped_at: Option<Instant>) -> bool {
    stopped_at.is_some_and(|stopped_at| stopped_at.elapsed() > TIME_TO_STOP)
}

fn storing(
    settings: Settings,
    white: Option<White>,
    storage: Storage,
    sender: Sender<Event>,
    ctx: egui::Context,
) -> Deliver {
    let mut number = storage.first_number;
    Box::new(move |picture| {
        let page = save_page(&picture, settings.color, white, &storage.folder, number)?;
        number += 1;
        let _ = sender.send(Event::Page(page));
        ctx.request_repaint();
        Ok(())
    })
}

/// Finding out what white looks like, from a blank sheet. Dropping it stops the scanner.
pub struct Measuring {
    pub white: Answer<White>,
    stop: Arc<AtomicBool>,
    stopped_at: Option<Instant>,
}

impl Measuring {
    pub fn start(
        ctx: &egui::Context,
        scanners: Arc<dyn Scanners>,
        scanner: Scanner,
        settings: Settings,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_scanner = stop.clone();
        let white = Answer::ask(ctx, move || measure(&*scanners, &scanner, settings, &stop_scanner));
        Self { white, stop, stopped_at: None }
    }

    /// Asks the scanner to stop. It is busy until the answer comes.
    pub fn stop(&mut self) {
        self.stop.store(true, Relaxed);
        self.stopped_at.get_or_insert_with(Instant::now);
    }

    pub fn is_stopping(&self) -> bool {
        self.stopped_at.is_some()
    }

    /// Whether the scanner has not even reacted to being stopped.
    pub fn is_stuck(&self) -> bool {
        has_waited_too_long(self.stopped_at)
    }
}

impl Drop for Measuring {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

fn measure(
    scanners: &dyn Scanners,
    scanner: &Scanner,
    settings: Settings,
    stop: &Arc<AtomicBool>,
) -> Result<White, ScanError> {
    let source = if settings.source.is_feeder() { PaperSource::Feeder } else { PaperSource::Glass };
    let (sender, whites) = channel();
    let has_enough = stop.clone();
    let deliver: Deliver = Box::new(move |picture| {
        // There may be more in the feeder than the one sheet.
        has_enough.store(true, Relaxed);
        // Only the first is waited for.
        let _ = sender.send(White::of_sheet(&picture));
        Ok(())
    });
    scanners.scan(scanner, Settings { source, ..settings }, stop, deliver)?;
    whites.try_recv().map_err(|_| ScanError::NoPage)?
}

/// If no thread can be started, whoever waits for `work` finds that it is gone.
fn in_background(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name("scanner".into()).spawn(work) {
        eprintln!("could not start a thread for the scanner: {error}");
    }
}
