//! Replaces the app with the newest release, when the user asks for it. Nothing else goes online.

mod install;
mod server;

use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::Duration;

use eframe::egui::{self, ViewportCommand};
use semver::Version;

pub use self::server::Server;
use self::server::{Download, Release};
use crate::NAME;
use crate::package::is_packaged;
use crate::screen::job::RepaintOnDrop;
use crate::theme::{self, COLORS};

const WIDTH: f32 = 340.0;
const REDRAW: Duration = Duration::from_millis(100);

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("GitHub can't be reached. Check your internet connection.")]
    Offline(#[source] ureq::Error),
    #[error("GitHub answered with error {0}. Try again later.")]
    Refused(u16),
    #[error("The newest release on GitHub can't be used. Nothing was changed.")]
    Unclear,
    #[error("The download stopped halfway. Nothing was changed.")]
    Interrupted(#[source] io::Error),
    #[error("The download did not arrive intact. Nothing was changed.")]
    Damaged,
    #[error("The app in this folder can't be replaced: {0}")]
    Install(#[source] io::Error),
    #[error("Stopped.")]
    Cancelled,
}

impl From<ureq::Error> for UpdateError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(code) => Self::Refused(code),
            error => Self::Offline(error),
        }
    }
}

type Answer<T> = Receiver<Result<T, UpdateError>>;

#[derive(Default)]
enum Step {
    #[default]
    Closed,
    Checking(Answer<Option<Release>>),
    UpToDate,
    Available(Release),
    Downloading {
        answer: Answer<()>,
        progress: Arc<Download>,
    },
    /// The new version is in place. The app restarts as soon as no tool is busy.
    Installed,
    Failed(String),
    /// The window is closing, and the new version opens after that.
    Restarting,
    /// The new version is in place, but the user wanted to keep this one open.
    Waiting,
}

/// What the user clicked.
enum Choice {
    Close,
    /// To keep the window open after the update.
    Later,
    Check,
    Install(Release),
}

pub struct Updates {
    server: Server,
    /// The file to replace.
    program: PathBuf,
    version: Version,
    step: Step,
}

impl Updates {
    pub fn new(server: Server, program: PathBuf, version: Version) -> Self {
        Self { server, program, version, step: Step::Closed }
    }

    /// For the program that is running. None if Windows updates it, as with the Microsoft Store.
    pub fn of_this_app() -> Option<Self> {
        if is_packaged() {
            return None;
        }
        let version = Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo only takes valid versions");
        // Without a path the app works as usual, and an update says that it can't replace the file.
        Some(Self::new(Server::github(), std::env::current_exe().unwrap_or_default(), version))
    }

    /// Only once the app runs, because until then the old version may still be needed.
    pub fn remove_leftovers(&self) {
        install::remove_leftovers(&self.program);
    }

    pub fn version(&self) -> &Version {
        &self.version
    }

    /// The words on the button in the list on the left.
    pub fn button(&self) -> &'static str {
        if matches!(self.step, Step::Waiting) { "Restart to update" } else { "Check for updates" }
    }

    pub fn clicked(&mut self, ctx: &egui::Context) {
        if matches!(self.step, Step::Waiting) { self.step = Step::Installed } else { self.check(ctx) }
    }

    /// The user would rather keep the window open.
    pub fn stay_open(&mut self) {
        if matches!(self.step, Step::Restarting) {
            self.step = Step::Waiting;
        }
    }

    /// Opens the new version, if the window was closed for that.
    pub fn on_exit(&self) {
        if matches!(self.step, Step::Restarting)
            && let Err(error) = Command::new(&self.program).spawn()
        {
            // There is no window left to say it in.
            rfd::MessageDialog::new()
                .set_title(NAME)
                .set_level(rfd::MessageLevel::Warning)
                .set_description(format!("{NAME} was updated, but could not be opened again: {error}"))
                .show();
        }
    }

    fn restart(&mut self, ctx: &egui::Context) {
        self.step = Step::Restarting;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn check(&mut self, ctx: &egui::Context) {
        let server = self.server.clone();
        self.step = Step::Checking(in_background(ctx, move || server.newest()));
    }

    fn install(&mut self, ctx: &egui::Context, release: Release) {
        let (server, program) = (self.server.clone(), self.program.clone());
        let progress = Arc::new(Download::default());
        let for_worker = progress.clone();
        let work = move || install::install(&server, &release, &program, &for_worker);
        self.step = Step::Downloading { answer: in_background(ctx, work), progress };
    }

    /// Takes in what the other thread found or did.
    fn update(&mut self, ctx: &egui::Context, is_busy: bool) {
        match &self.step {
            Step::Checking(answer) => {
                if let Some(found) = received(answer) {
                    self.step = match found {
                        Ok(Some(release)) if release.version > self.version => Step::Available(release),
                        Ok(_) => Step::UpToDate,
                        Err(error) => Step::Failed(error.to_string()),
                    };
                }
            }
            Step::Downloading { answer, .. } => match received(answer) {
                Some(Ok(())) => self.step = Step::Installed,
                Some(Err(error)) => self.step = Step::Failed(error.to_string()),
                None => {}
            },
            _ => {}
        }
        if matches!(self.step, Step::Installed) && !is_busy {
            self.restart(ctx);
        }
    }

    /// Shows how it goes on top of the window, if the user asked for an update. `is_busy` is
    /// whether a tool is making a file, which a restart would stop.
    pub fn show(&mut self, ctx: &egui::Context, is_busy: bool) {
        self.update(ctx, is_busy);
        if matches!(self.step, Step::Closed | Step::Restarting | Step::Waiting) {
            return;
        }
        let frame = egui::Frame::new().fill(COLORS.surface).corner_radius(16.0).inner_margin(24.0);
        let dialog = egui::Modal::new(egui::Id::unique("update")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH);
            self.dialog(ui)
        });
        // An update is only stopped with its own button.
        let is_updating = matches!(self.step, Step::Downloading { .. } | Step::Installed);
        let dismissed = dialog.should_close() && !is_updating;
        match dialog.inner.or(dismissed.then_some(Choice::Close)) {
            Some(Choice::Close) => self.close(),
            Some(Choice::Later) => self.step = Step::Waiting,
            Some(Choice::Check) => self.check(ctx),
            Some(Choice::Install(release)) => self.install(ctx, release),
            None => return,
        }
        ctx.request_repaint();
    }

    /// The connection may have stalled, so this doesn't wait until the download has really stopped.
    fn close(&mut self) {
        let is_too_late = matches!(&self.step, Step::Downloading { progress, .. } if !progress.cancel());
        if !is_too_late {
            self.step = Step::Closed;
        }
    }

    fn dialog(&self, ui: &mut egui::Ui) -> Option<Choice> {
        let half = WIDTH / 2.0;
        match &self.step {
            Step::Checking(_) => {
                heading(ui, "Checking for updates…");
                ui.add(egui::Spinner::new().color(COLORS.accent));
                ui.add_space(16.0);
                theme::button(ui, "", "Cancel", true).clicked().then_some(Choice::Close)
            }
            Step::UpToDate => {
                heading(ui, "You have the latest version");
                ui.label(format!("This is version {}.", self.version));
                ui.add_space(16.0);
                theme::primary_button(ui, "OK", half, true).clicked().then_some(Choice::Close)
            }
            Step::Available(release) => {
                heading(ui, &format!("Version {} is available", release.version));
                ui.label(format!(
                    "You have version {}. The app restarts after the update, so export your work first.",
                    self.version
                ));
                ui.add_space(16.0);
                let install = || Choice::Install(release.clone());
                two_buttons(ui, "Update", "Not now")
                    .map(|first| if first { install() } else { Choice::Close })
            }
            Step::Downloading { progress, .. } => {
                heading(ui, "Updating…");
                let bar = egui::ProgressBar::new(progress.fraction().unwrap_or(0.0));
                ui.add(bar.desired_height(6.0).fill(COLORS.accent));
                ui.add_space(16.0);
                ui.ctx().request_repaint_after(REDRAW);
                theme::button(ui, "", "Cancel", true).clicked().then_some(Choice::Close)
            }
            Step::Installed => {
                heading(ui, "The update is ready");
                ui.label("The app restarts when the file you are making is finished.");
                ui.add_space(16.0);
                theme::button(ui, "", "Restart later", true).clicked().then_some(Choice::Later)
            }
            Step::Failed(reason) => {
                heading(ui, "The app was not updated");
                ui.label(reason);
                ui.add_space(16.0);
                two_buttons(ui, "Try again", "Close")
                    .map(|first| if first { Choice::Check } else { Choice::Close })
            }
            Step::Closed | Step::Restarting | Step::Waiting => None,
        }
    }
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(theme::strong(text, 18.0));
    ui.add_space(8.0);
}

/// Returns whether it was the first one that was clicked, if any was.
fn two_buttons(ui: &mut egui::Ui, first: &str, second: &str) -> Option<bool> {
    ui.horizontal(|ui| {
        let first = theme::primary_button(ui, first, WIDTH / 2.0, true).clicked();
        let second = theme::button(ui, "", second, true).clicked();
        (first || second).then_some(first)
    })
    .inner
}

fn in_background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> Result<T, UpdateError> + Send + 'static,
) -> Answer<T> {
    let (sender, answer) = channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        let _wake = RepaintOnDrop(ctx);
        // Sending only fails when the user has stopped waiting.
        let _ = sender.send(work());
    });
    answer
}

fn received<T>(answer: &Answer<T>) -> Option<Result<T, UpdateError>> {
    match answer.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            Some(Err(UpdateError::Interrupted(io::ErrorKind::UnexpectedEof.into())))
        }
    }
}
