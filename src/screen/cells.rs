//! Where each card of the grid goes. Positions are relative to the first card's corner.

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};

use super::paper::A4_RATIO;

const GAP: Vec2 = vec2(16.0, 20.0);
/// Space under the page for the name and the page count.
pub const CAPTION_HEIGHT: f32 = 44.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cells {
    pub columns: usize,
    size: Vec2,
}

impl Cells {
    /// As many columns of at least `card_width` as fit in `width`. The cards share what is left over.
    pub fn fit(width: f32, card_width: f32) -> Self {
        let columns = ((width + GAP.x) / (card_width + GAP.x)).floor().max(1.0);
        let card = ((width + GAP.x) / columns - GAP.x).max(1.0);
        Self { columns: columns as usize, size: vec2(card, card / A4_RATIO + CAPTION_HEIGHT) }
    }

    pub fn rect(&self, index: usize) -> Rect {
        let step = self.size + GAP;
        let (column, row) = (index % self.columns, index / self.columns);
        Rect::from_min_size(pos2(column as f32 * step.x, row as f32 * step.y), self.size)
    }

    pub fn size(&self) -> Vec2 {
        self.size
    }

    /// The place among `count` cards that is closest to `pos`.
    pub fn index_at(&self, pos: Pos2, count: usize) -> usize {
        let step = self.size + GAP;
        // Turning a negative number into a usize gives zero, which is the nearest cell.
        let column = ((pos.x / step.x) as usize).min(self.columns - 1);
        let row = (pos.y / step.y) as usize;
        (row * self.columns + column).min(count.saturating_sub(1))
    }

    pub fn height(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns);
        (rows as f32 * (self.size.y + GAP.y) - GAP.y).max(0.0)
    }
}

/// The part of a card that shows the page.
pub fn page_tile(card: Rect) -> Rect {
    Rect::from_min_max(card.min, card.max - vec2(0.0, CAPTION_HEIGHT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_width_with_columns() {
        for (width, columns, card) in [(332.0, 3, 100.0), (331.0, 2, 157.5), (60.0, 1, 60.0)] {
            let cells = Cells::fit(width, 100.0);

            assert_eq!(cells.columns, columns, "in {width}");
            assert_eq!(cells.size().x, card, "in {width}");
            assert!(cells.rect(columns - 1).right() <= width + 0.01);
        }
    }

    #[test]
    fn finds_the_cell_under_a_position() {
        let cells = Cells::fit(332.0, 100.0);

        for index in 0..7 {
            assert_eq!(cells.index_at(cells.rect(index).center(), 7), index);
        }
        assert_eq!(cells.index_at(pos2(-50.0, -50.0), 7), 0);
        assert_eq!(cells.index_at(pos2(900.0, 10.0), 7), 2, "right of the first row");
        assert_eq!(cells.index_at(pos2(900.0, 9000.0), 7), 6, "below everything");
    }
}
