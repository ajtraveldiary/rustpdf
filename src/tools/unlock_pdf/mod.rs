//! Removes the password from a PDF for someone who knows it.

mod unlock;

use eframe::egui::{self, Color32};

pub use self::unlock::remove_password;
use crate::pdf::render::OpenProblem;
use crate::screen::grid::Mode;
use crate::screen::job::{Done, Work};
use crate::screen::pages::{PageScreen, PageTask, Pages, Words, opening_problem};
use crate::screen::save::{Compressed, Plan};
use crate::theme::{self, COLORS, icon, tool_color};

pub type UnlockPdfTool = PageScreen<Unlock>;

#[derive(Default)]
pub struct Unlock {
    /// Forgotten as soon as it is no longer needed, and never stored.
    password: String,
    readable: bool,
}

impl PageTask for Unlock {
    const WORDS: Words = Words {
        name: "Remove password",
        description: "Make an unlocked copy",
        hint: "You need to know the password. The original stays locked.",
        suffix: " unlocked",
    };
    const ICON: &'static str = icon::UNLOCK;
    const COLOR: Color32 = tool_color::YELLOW;

    fn mode(&self) -> Mode {
        Mode::Look
    }

    fn opened(&mut self) {
        *self = Self::default();
    }

    fn saved(&mut self) {
        *self = Self::default();
    }

    fn options(&mut self, ui: &mut egui::Ui, pages: &mut Pages, enabled: bool) -> bool {
        if pages.problem() != Some(OpenProblem::Locked) {
            if pages.count() > 0 {
                ui.label("This PDF opens without a password.");
                ui.colored_label(
                    COLORS.muted,
                    "If printing or editing is restricted, a copy made here has no such restrictions.",
                );
            }
            return false;
        }
        let label = ui.colored_label(COLORS.muted, "Password");
        let field = theme::password_field(ui, &mut self.password, self.readable, enabled);
        let field = field.labelled_by(label.id);
        theme::checkbox(ui, &mut self.readable, "Show password", enabled);
        field.changed()
    }

    fn plan(&self, pages: &Pages) -> Plan {
        let locked = pages.problem() == Some(OpenProblem::Locked);
        let hint = match locked {
            true if self.password.is_empty() => Some((COLORS.muted, "Type its password first.".to_string())),
            true => None,
            false => opening_problem(pages),
        };
        Plan {
            ending: ".pdf",
            compressed: Some(Compressed::PDF),
            action: "Export".to_string(),
            busy: "Unlocking…",
            ready: if locked { !self.password.is_empty() } else { pages.count() > 0 },
            hint,
        }
    }

    fn work(&self, pages: &Pages) -> Work {
        let input = pages.path().to_path_buf();
        let password = self.password.clone();
        Box::new(move |output, if_taken, _| {
            let warnings = remove_password(&input, &password, output, if_taken)?;
            Ok(Done { summary: "Password removed".to_string(), warnings, ..Done::default() })
        })
    }
}
