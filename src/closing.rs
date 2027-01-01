//! Asks before the window closes, if that would lose work.

use eframe::egui::{self, ViewportCommand};

use crate::theme::{self, COLORS};

const WIDTH: f32 = 340.0;

#[derive(Default)]
pub struct Closing {
    is_asking: bool,
    is_decided: bool,
}

impl Closing {
    /// Whether the question is on the screen.
    pub fn is_asking(&self) -> bool {
        self.is_asking
    }

    pub fn is_decided(&self) -> bool {
        self.is_decided
    }

    /// Keeps the window open while the user decides. `unsaved` says what would be lost, if anything.
    /// Returns whether the question is on the screen.
    pub fn asks(&mut self, ctx: &egui::Context, unsaved: Option<&str>) -> bool {
        let Some(unsaved) = unsaved.filter(|_| !self.is_decided) else {
            self.is_asking = false;
            return false;
        };
        if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.is_asking = true;
        }
        if self.is_asking {
            self.ask(ctx, unsaved);
        }
        self.is_asking
    }

    fn ask(&mut self, ctx: &egui::Context, unsaved: &str) {
        let frame = egui::Frame::new().fill(COLORS.surface).corner_radius(16.0).inner_margin(24.0);
        let question = egui::Modal::new(egui::Id::unique("closing")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.label(theme::strong("Close without saving?", 18.0));
            ui.add_space(8.0);
            ui.label(unsaved);
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let stay = theme::primary_button(ui, "Keep open", WIDTH / 2.0, true).clicked();
                let close = theme::button(ui, "", "Close anyway", true).clicked();
                (stay, close)
            })
            .inner
        });
        let (stay, close) = question.inner;
        if close {
            self.is_decided = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if stay || close || question.should_close() {
            self.is_asking = false;
            ctx.request_repaint();
        }
    }
}
