//! Paints pages.

use eframe::egui::epaint::{RectShape, Shadow};
use eframe::egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2,
};

use super::files::InputFile;
use super::previews::{Detail, Picture, Previews};
use crate::pdf::{PageChoice, Turn};
use crate::theme::{self, COLORS};

/// Width over height of an A4 page, used until the real page is known.
pub const A4_RATIO: f32 = 0.707;
const WHOLE_TEXTURE: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// Paints a tile that a page fills. Pages of another shape keep it, with white around them.
pub fn paint_tile(painter: &Painter, tile: Rect, page: Option<(&TextureHandle, Turn)>, outline: Stroke) {
    painter.rect_filled(tile, theme::RADIUS, Color32::WHITE);
    if let Some((texture, turn)) = page {
        let seen = fit(ratio(texture, turn), tile.size());
        // The shape is turned around its center after it is laid out.
        let laid_out = if turn.is_sideways() { seen.yx() } else { seen };
        let rect = Rect::from_center_size(tile.center(), laid_out);
        let mut picture = RectShape::filled(rect, theme::RADIUS, Color32::WHITE);
        picture.angle = f32::from(turn.degrees()).to_radians();
        painter.add(picture.with_texture(texture.id(), WHOLE_TEXTURE));
    }
    painter.rect_stroke(tile, theme::RADIUS, outline, StrokeKind::Outside);
}

/// The shadow of a tile that was picked up.
pub fn paint_shadow(painter: &Painter, tile: Rect) {
    let shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: COLORS.shadow };
    painter.add(shadow.as_shape(tile, theme::RADIUS));
}

/// Paints one page as large as fits in `area`, and returns where it is.
pub fn paint_page(
    painter: &Painter,
    area: Rect,
    align: Align2,
    page: Option<(&TextureHandle, Turn)>,
) -> Rect {
    let ratio = page.map_or(A4_RATIO, |(texture, turn)| ratio(texture, turn));
    let rect = align.align_size_within_rect(fit(ratio, area.size()), area);
    paint_tile(painter, rect, page, Stroke::new(1.0, COLORS.line));
    rect
}

/// Like [`paint_page`], sharp at any size. Shows the small picture until the large one is ready.
pub fn paint_sharp_page(
    painter: &Painter,
    area: Rect,
    align: Align2,
    previews: &mut Previews,
    file: &InputFile,
    PageChoice { page, turn }: PageChoice,
) -> Rect {
    let picture = match previews.picture(file, page, Detail::Large) {
        Picture::Ready(texture) => Some(texture),
        // The small picture is usually there already, so the page never flashes white.
        Picture::Loading => match previews.picture(file, page, Detail::Thumbnail) {
            Picture::Ready(texture) => Some(texture),
            Picture::Loading | Picture::Failed => None,
        },
        Picture::Failed => {
            let sheet = paint_page(painter, area, align, None);
            paint_problem(painter, sheet, theme::icon::WARNING, "This page can't be shown");
            return sheet;
        }
    };
    paint_page(painter, area, align, picture.as_ref().map(|texture| (texture, turn)))
}

/// Marks a sheet whose page cannot be shown.
pub fn paint_problem(painter: &Painter, sheet: Rect, icon: &str, message: &str) {
    let center = sheet.center();
    let font = FontId::proportional(12.0);
    painter.text(center - vec2(0.0, 14.0), Align2::CENTER_CENTER, icon, theme::icons(24.0), COLORS.muted);
    painter.text(center + vec2(0.0, 14.0), Align2::CENTER_CENTER, message, font, COLORS.muted);
}

/// Width over height of a page as it is seen.
fn ratio(texture: &TextureHandle, turn: Turn) -> f32 {
    let size = texture.resolution_vec2();
    if turn.is_sideways() { size.y / size.x } else { size.x / size.y }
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
