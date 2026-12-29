//! Paints pages as sheets of paper lying on the table.

use eframe::egui::epaint::Shadow;
use eframe::egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2,
};

use crate::theme::{self, Palette};

/// Width over height of an A4 page, used until the real page is known.
const A4_RATIO: f32 = 0.707;
const PAPER_RADIUS: f32 = 2.0;
/// How far each sheet of a stack peeks out from under the one above it.
const SHEET_STEP: f32 = 4.0;
const WHOLE_TEXTURE: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// How many sheets show under the first page: a hint of how thick the document is.
pub fn sheets_below(page_count: usize) -> u8 {
    match page_count {
        0 | 1 => 0,
        2..=9 => 1,
        _ => 2,
    }
}

/// Paints a stack standing in the bottom left of `area`. Returns where its top sheet is.
pub fn paint_stack(
    painter: &Painter,
    area: Rect,
    page: Option<&TextureHandle>,
    sheets_below: u8,
    colors: &Palette,
) -> Rect {
    let overhang = f32::from(sheets_below) * SHEET_STEP;
    let size = fit(page_ratio(page), area.size() - Vec2::splat(overhang));
    let top = Rect::from_min_size(area.left_bottom() - vec2(0.0, size.y), size);
    for step in (1..=sheets_below).rev() {
        let offset = f32::from(step) * SHEET_STEP;
        paint_sheet(painter, top.translate(vec2(offset, -offset)), colors);
    }
    paint_page(painter, top, page, colors);
    top
}

/// Paints one page as large as fits in the middle of `area`.
pub fn paint_centered(painter: &Painter, area: Rect, page: Option<&TextureHandle>, colors: &Palette) -> Rect {
    let rect = Rect::from_center_size(area.center(), fit(page_ratio(page), area.size()));
    paint_page(painter, rect, page, colors);
    rect
}

/// Marks a sheet whose page cannot be shown.
pub fn paint_problem(painter: &Painter, sheet: Rect, icon: &str, message: &str) {
    // Paper is white in both themes, so this grey is too.
    let grey = Color32::from_gray(0x60);
    let center = sheet.center();
    painter.text(center - vec2(0.0, 14.0), Align2::CENTER_CENTER, icon, theme::icons(24.0), grey);
    painter.text(center + vec2(0.0, 14.0), Align2::CENTER_CENTER, message, FontId::proportional(12.0), grey);
}

fn paint_page(painter: &Painter, rect: Rect, page: Option<&TextureHandle>, colors: &Palette) {
    paint_sheet(painter, rect, colors);
    if let Some(texture) = page {
        painter.image(texture.id(), rect, WHOLE_TEXTURE, Color32::WHITE);
    }
}

fn paint_sheet(painter: &Painter, rect: Rect, colors: &Palette) {
    let shadow = Shadow { offset: [0, 2], blur: 8, spread: 0, color: colors.shadow };
    painter.add(shadow.as_shape(rect, PAPER_RADIUS));
    painter.rect(rect, PAPER_RADIUS, Color32::WHITE, Stroke::new(1.0, colors.line), StrokeKind::Outside);
}

fn page_ratio(page: Option<&TextureHandle>) -> f32 {
    page.map_or(A4_RATIO, |texture| texture.resolution_vec2().x / texture.resolution_vec2().y)
}

/// The largest size with the given width-to-height ratio that fits in `space`.
fn fit(ratio: f32, space: Vec2) -> Vec2 {
    let space = space.max(Vec2::splat(1.0));
    if ratio * space.y <= space.x { vec2(ratio * space.y, space.y) } else { vec2(space.x, space.x / ratio) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_keeps_its_shape_and_stays_inside() {
        assert_eq!(fit(0.5, vec2(100.0, 100.0)), vec2(50.0, 100.0));
        assert_eq!(fit(2.0, vec2(100.0, 100.0)), vec2(100.0, 50.0));
    }
}
