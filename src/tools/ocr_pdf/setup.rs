//! Looks for Tesseract, and helps to install what is missing.

use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Stroke};

use super::engine::{Engine, Language};
use crate::theme::{self, COLORS, icon};

/// The installer itself, so that nobody has to pick the right file from a list.
const INSTALLER: &str = "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe";
/// How long to go on with what was found, so that something installed meanwhile is noticed.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    Program,
    Language(Language),
}

impl Missing {
    fn title(self) -> String {
        match self {
            Self::Program => "Tesseract is not installed".to_string(),
            Self::Language(language) => format!("Tesseract can't read {language:?} yet"),
        }
    }

    fn steps(self) -> [String; 2] {
        let (first, language) = match self {
            Self::Program => (
                "1. Download Tesseract, the free program that reads the text, and run it.",
                Language::Malayalam,
            ),
            Self::Language(language) => {
                ("1. Download the installer of Tesseract and run it again.", language)
            }
        };
        let second = format!("2. In the installer, open Additional language data and tick {language:?}.");
        [first.to_string(), second]
    }
}

#[derive(Default)]
pub struct Setup {
    /// `None` until the first search is done.
    engine: Option<Option<Engine>>,
    search: Option<Receiver<Option<Engine>>>,
    last_search: Option<Instant>,
    browser_failed: bool,
}

impl Setup {
    pub fn engine(&self) -> Option<&Engine> {
        self.engine.as_ref()?.as_ref()
    }

    /// What has to be installed to read `languages`. `None` as well while that is not known yet.
    pub fn missing(&self, languages: &[Language]) -> Option<Missing> {
        let Some(engine) = self.engine.as_ref()? else {
            return Some(Missing::Program);
        };
        languages.iter().copied().find(|language| !engine.knows(*language)).map(Missing::Language)
    }

    /// Searches on another thread, because folders on a network can take long to answer.
    pub fn look(&mut self, ctx: &egui::Context) {
        if let Some(found) = self.search.as_ref().and_then(|search| search.try_recv().ok()) {
            self.engine = Some(found);
            self.search = None;
        }
        let is_due = self.last_search.is_none_or(|last| last.elapsed() > LOOK_AGAIN);
        if self.search.is_none() && is_due {
            let (sender, search) = channel();
            let ctx = ctx.clone();
            thread::spawn(move || {
                // Sending only fails when the window has been closed.
                let _ = sender.send(Engine::find());
                ctx.request_repaint();
            });
            self.search = Some(search);
            self.last_search = Some(Instant::now());
        }
    }

    /// Says what is missing and how to get it.
    pub fn show(&mut self, ui: &mut egui::Ui, missing: Missing) {
        // The message goes away by itself after installing, even if nobody touches the window.
        ui.ctx().request_repaint_after(LOOK_AGAIN);
        egui::Frame::new()
            .fill(COLORS.danger.gamma_multiply(0.07))
            .stroke(Stroke::new(1.0, COLORS.danger))
            .corner_radius(theme::RADIUS)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let warning = egui::RichText::new(icon::WARNING).font(theme::icons(18.0));
                    ui.colored_label(COLORS.danger, warning);
                    ui.label(theme::strong(missing.title(), 16.0).color(COLORS.danger));
                });
                for step in missing.steps() {
                    ui.label(step);
                }
                ui.colored_label(COLORS.muted, "This message goes away when it is installed.");
                ui.add_space(4.0);
                if theme::primary_button(ui, "Download Tesseract", 0.0, true).clicked() {
                    self.browser_failed = opener::open(INSTALLER).is_err();
                }
                if self.browser_failed {
                    let help = format!("Your browser could not be opened. Download it from {INSTALLER}");
                    ui.colored_label(COLORS.danger, help);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use tempfile::TempDir;

    use super::*;

    const BOTH: [Language; 2] = [Language::English, Language::Malayalam];

    fn found(engine: Option<Engine>) -> Setup {
        Setup { engine: Some(engine), ..Setup::default() }
    }

    fn shown(missing: Missing) -> Harness<'static> {
        Harness::new_ui(move |ui| {
            theme::install(ui.ctx());
            Setup::default().show(ui, missing);
        })
    }

    #[test]
    fn nothing_is_called_missing_before_the_search_is_done() {
        assert_eq!(Setup::default().missing(&BOTH), None);
        assert_eq!(found(None).missing(&BOTH), Some(Missing::Program));
    }

    #[test]
    fn malayalam_is_only_missing_when_it_is_wanted() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir(dir.path().join("tessdata")).unwrap();
        for file in ["tesseract.exe", "tessdata/eng.traineddata"] {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        let setup = found(Engine::in_folder(dir.path().to_path_buf()));

        assert_eq!(setup.missing(&BOTH), Some(Missing::Language(Language::Malayalam)));
        assert_eq!(setup.missing(&[Language::English]), None);
    }

    #[test]
    fn says_how_to_get_what_is_missing() {
        for (missing, title) in [
            (Missing::Program, "Tesseract is not installed"),
            (Missing::Language(Language::Malayalam), "Tesseract can't read Malayalam yet"),
        ] {
            let window = shown(missing);

            assert!(window.query_by_label(title).is_some(), "{title}");
            assert!(window.query_by_label_contains("tick Malayalam").is_some());
            assert!(window.query_by_role_and_label(Role::Button, "Download Tesseract").is_some());
        }
    }
}
