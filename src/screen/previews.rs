//! Page pictures and page counts, prepared on other threads so the window never waits.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use hayro::hayro_syntax::Pdf;
use image::DynamicImage;

use super::files::{FileId, InputFile};
use crate::pdf::render::{OpenProblem, draw_page, is_picture, open_pdf, open_picture};

const WORKERS: usize = 3;
/// Generous, because deeply nested PDFs are drawn by recursion.
const WORKER_STACK_BYTES: usize = 32 * 1024 * 1024;
/// Pictures kept in memory. The ones unseen for longest are dropped first.
const MAX_THUMBNAILS: usize = 200;
const MAX_LARGE_PAGES: usize = 6;
/// How long a worker keeps a PDF in memory after its last page was asked for.
const KEEP_OPEN: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Detail {
    Thumbnail,
    Large,
}

impl Detail {
    fn longest_side(self) -> f32 {
        match self {
            Self::Thumbnail => 480.0,
            Self::Large => 1800.0,
        }
    }

    fn limit(self) -> usize {
        match self {
            Self::Thumbnail => MAX_THUMBNAILS,
            Self::Large => MAX_LARGE_PAGES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PageKey {
    file: FileId,
    page: usize,
    detail: Detail,
}

#[derive(Clone)]
pub enum Picture {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct Entry {
    picture: Picture,
    last_seen: u64,
}

impl Entry {
    /// Whether it was on screen in the frame before `frame`, or since.
    fn seen_lately(&self, frame: u64) -> bool {
        self.last_seen + 1 >= frame
    }
}

/// A file a worker has open. A picture counts as a file with one page.
enum Opened {
    Pdf(Pdf),
    Picture(DynamicImage),
}

impl Opened {
    fn new(file: &InputFile) -> Result<Self, OpenProblem> {
        if is_picture(&file.path) {
            return open_picture(&file.path).map(Self::Picture).map_err(|_| OpenProblem::Unreadable);
        }
        open_pdf(&file.path).map(Self::Pdf)
    }

    fn page_count(&self) -> usize {
        match self {
            Self::Pdf(pdf) => pdf.pages().len(),
            Self::Picture(_) => 1,
        }
    }

    fn draw(&self, page: usize, longest_side: f32) -> Option<ColorImage> {
        match self {
            Self::Pdf(pdf) => {
                let drawn = draw_page(pdf, page, longest_side)?;
                let size = [usize::from(drawn.width()), usize::from(drawn.height())];
                Some(ColorImage::from_rgba_premultiplied(size, drawn.data_as_u8_slice()))
            }
            Self::Picture(picture) => {
                let side = longest_side as u32;
                let small = picture.width().max(picture.height()) <= side;
                let shown = if small { picture.to_rgba8() } else { picture.thumbnail(side, side).to_rgba8() };
                let size = [shown.width() as usize, shown.height() as usize];
                Some(ColorImage::from_rgba_unmultiplied(size, &shown))
            }
        }
    }
}

struct Job {
    file: InputFile,
    task: Task,
}

enum Task {
    CountPages,
    Draw(PageKey),
}

enum Finished {
    Counted(FileId, Result<usize, OpenProblem>),
    Drawn(PageKey, Option<ColorImage>),
}

pub struct Previews {
    jobs: Arc<JobStack>,
    finished: Receiver<Finished>,
    page_counts: HashMap<FileId, Option<Result<usize, OpenProblem>>>,
    pictures: HashMap<PageKey, Entry>,
    frame: u64,
}

impl Previews {
    pub fn new(ctx: &Context) -> Self {
        let jobs = Arc::new(JobStack::default());
        let (sender, finished) = channel();
        for _ in 0..WORKERS {
            let (jobs, sender, ctx) = (jobs.clone(), sender.clone(), ctx.clone());
            let worker = thread::Builder::new().name("pdf-preview".into()).stack_size(WORKER_STACK_BYTES);
            if let Err(error) = worker.spawn(move || work(&jobs, &sender, &ctx)) {
                // The app still merges without previews; they just stay on "loading".
                eprintln!("could not start a preview thread: {error}");
            }
        }
        Self { jobs, finished, page_counts: HashMap::new(), pictures: HashMap::new(), frame: 0 }
    }

    /// Takes in finished work. Call once per frame, before anything is drawn.
    pub fn update(&mut self, ctx: &Context) {
        self.frame += 1;
        self.cancel_unseen();
        for done in self.finished.try_iter() {
            match done {
                Finished::Counted(file, count) => {
                    self.page_counts.insert(file, Some(count));
                }
                Finished::Drawn(key, image) => {
                    let picture = image.map_or(Picture::Failed, |image| {
                        Picture::Ready(ctx.load_texture("pdf page", image, TextureOptions::LINEAR))
                    });
                    self.pictures.insert(key, Entry { picture, last_seen: self.frame });
                }
            }
        }
        for detail in [Detail::Thumbnail, Detail::Large] {
            self.drop_oldest(detail);
        }
    }

    /// How many pages a file has, once known.
    pub fn page_count(&mut self, file: &InputFile) -> Option<Result<usize, OpenProblem>> {
        *self.page_counts.entry(file.id).or_insert_with(|| {
            self.jobs.push(Job { file: file.clone(), task: Task::CountPages });
            None
        })
    }

    pub fn picture(&mut self, file: &InputFile, page: usize, detail: Detail) -> Picture {
        let key = PageKey { file: file.id, page, detail };
        let entry = self.pictures.entry(key).or_insert_with(|| {
            self.jobs.push(Job { file: file.clone(), task: Task::Draw(key) });
            Entry { picture: Picture::Loading, last_seen: 0 }
        });
        entry.last_seen = self.frame;
        entry.picture.clone()
    }

    /// Forgets pages that went out of view before a worker got to them.
    fn cancel_unseen(&mut self) {
        let (pictures, frame) = (&self.pictures, self.frame);
        let unseen = |key: &PageKey| pictures.get(key).is_none_or(|entry| !entry.seen_lately(frame));
        for key in self.jobs.cancel(unseen) {
            self.pictures.remove(&key);
        }
    }

    fn drop_oldest(&mut self, detail: Detail) {
        let mut ready: Vec<(u64, PageKey)> = self
            .pictures
            .iter()
            .filter(|(key, entry)| key.detail == detail && !matches!(entry.picture, Picture::Loading))
            .map(|(key, entry)| (entry.last_seen, *key))
            .collect();
        let surplus = ready.len().saturating_sub(detail.limit());
        // Dropping a page that is on screen would only have it drawn again at once.
        ready.retain(|(_, key)| !self.pictures[key].seen_lately(self.frame));
        if surplus == 0 {
            return;
        }
        ready.sort_unstable_by_key(|(last_seen, _)| *last_seen);
        for (_, key) in ready.iter().take(surplus) {
            self.pictures.remove(key);
        }
    }
}

impl Drop for Previews {
    fn drop(&mut self) {
        self.jobs.close();
    }
}

fn work(jobs: &JobStack, finished: &Sender<Finished>, ctx: &Context) {
    // Pages of one PDF are usually drawn in a row, so the last one stays open.
    let mut last: Option<(FileId, Result<Opened, OpenProblem>)> = None;
    loop {
        let Job { file, task } = match jobs.next(last.as_ref().map(|_| KEEP_OPEN)) {
            Next::Job(job) => job,
            Next::Idle => {
                last = None;
                continue;
            }
            Next::Closed => return,
        };
        // A damaged PDF may make the renderer panic. That costs its preview, not the app.
        let done = catch_unwind(AssertUnwindSafe(|| {
            if last.as_ref().is_none_or(|(id, _)| *id != file.id) {
                last = Some((file.id, Opened::new(&file)));
            }
            let opened =
                last.as_ref().map_or(Err(OpenProblem::Unreadable), |(_, file)| file.as_ref().map_err(|p| *p));
            match &task {
                Task::CountPages => Finished::Counted(file.id, opened.map(Opened::page_count)),
                Task::Draw(key) => {
                    let image = opened.ok().and_then(|file| file.draw(key.page, key.detail.longest_side()));
                    Finished::Drawn(*key, image)
                }
            }
        }));
        let done = done.unwrap_or_else(|_| {
            last = None;
            match task {
                Task::CountPages => Finished::Counted(file.id, Err(OpenProblem::Unreadable)),
                Task::Draw(key) => Finished::Drawn(key, None),
            }
        });
        if finished.send(done).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

/// Newest job first, so that whatever just scrolled into view is drawn next.
#[derive(Default)]
struct JobStack {
    state: Mutex<JobState>,
    changed: Condvar,
}

enum Next {
    Job(Job),
    /// Nothing came in for a while.
    Idle,
    /// The app is closing.
    Closed,
}

#[derive(Default)]
struct JobState {
    jobs: Vec<Job>,
    closed: bool,
}

impl JobStack {
    fn push(&self, job: Job) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).jobs.push(job);
        self.changed.notify_one();
    }

    /// Takes out the page jobs that `unwanted` picks, and says which they were.
    fn cancel(&self, unwanted: impl Fn(&PageKey) -> bool) -> Vec<PageKey> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let is_unwanted = |job: &mut Job| matches!(&job.task, Task::Draw(key) if unwanted(key));
        let cancelled = state.jobs.extract_if(.., is_unwanted);
        cancelled
            .filter_map(|job| match job.task {
                Task::Draw(key) => Some(key),
                Task::CountPages => None,
            })
            .collect()
    }

    /// Waits for a job, but no longer than `patience` if there is a limit.
    fn next(&self, patience: Option<Duration>) -> Next {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let nothing_to_do = |state: &mut JobState| state.jobs.is_empty() && !state.closed;
        let mut state = match patience {
            None => self.changed.wait_while(state, nothing_to_do).unwrap_or_else(PoisonError::into_inner),
            Some(patience) => {
                let waited = self.changed.wait_timeout_while(state, patience, nothing_to_do);
                waited.unwrap_or_else(PoisonError::into_inner).0
            }
        };
        if state.closed {
            return Next::Closed;
        }
        state.jobs.pop().map_or(Next::Idle, Next::Job)
    }

    fn close(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::files::FileList;

    #[test]
    fn a_page_that_left_the_screen_is_not_drawn() {
        let mut list = FileList::default();
        list.add(vec!["a.pdf".into()]);
        let file = &list.files()[0];
        let key = |page| PageKey { file: file.id, page, detail: Detail::Thumbnail };
        let jobs = JobStack::default();
        jobs.push(Job { file: file.clone(), task: Task::CountPages });
        for page in 0..3 {
            jobs.push(Job { file: file.clone(), task: Task::Draw(key(page)) });
        }

        let cancelled = jobs.cancel(|key| key.page != 1);

        assert_eq!(cancelled, [key(0), key(2)]);
        assert!(matches!(jobs.next(None), Next::Job(Job { task: Task::Draw(left), .. }) if left == key(1)));
        assert!(matches!(jobs.next(None), Next::Job(Job { task: Task::CountPages, .. })));
        assert!(matches!(jobs.next(Some(Duration::ZERO)), Next::Idle));
    }
}
