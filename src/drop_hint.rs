//! The invitation that covers the window while files are dragged over it.

use eframe::egui::{self, Align2, LayerId, Order, Rect, Stroke, StrokeKind, vec2};

use crate::theme::{self, COLORS};

/// Paints the hint over `ui`, if there are files to drop. `text` gets how many there are.
pub fn paint(ui: &egui::Ui, text: impl FnOnce(usize) -> String) {
    let hovering = ui.input(|input| input.raw.hovered_files.len());
    if hovering == 0 {
        return;
    }
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Foreground, ui.scope_id().with("drop")));
    let area = ui.max_rect().shrink(12.0);
    painter.rect(
        area,
        theme::RADIUS,
        COLORS.tint.gamma_multiply(0.9),
        Stroke::new(2.0, COLORS.accent),
        StrokeKind::Inside,
    );
    let text = painter.layout_no_wrap(text(hovering), theme::medium(16.0), COLORS.on_accent);
    let pill = Rect::from_center_size(area.center(), text.size() + vec2(48.0, 24.0));
    painter.rect_filled(pill, pill.height() / 2.0, COLORS.accent);
    let corner = Align2::CENTER_CENTER.align_size_within_rect(text.size(), pill).min;
    painter.galley(corner, text, COLORS.on_accent);
}
