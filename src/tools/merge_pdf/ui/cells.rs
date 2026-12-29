//! Where each card of the grid goes. Positions are relative to the first card's corner.

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};

const GAP: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cells {
    pub columns: usize,
    size: Vec2,
}

impl Cells {
    /// As many columns as fit in `width`, but at least one.
    pub fn fit(width: f32, size: Vec2) -> Self {
        let columns = ((width + GAP) / (size.x + GAP)).floor().max(1.0) as usize;
        Self { columns, size }
    }

    pub fn rect(&self, index: usize) -> Rect {
        let step = self.step();
        let (column, row) = (index % self.columns, index / self.columns);
        Rect::from_min_size(pos2(column as f32 * step.x, row as f32 * step.y), self.size)
    }

    /// The place among `count` cards that is closest to `pos`.
    pub fn index_at(&self, pos: Pos2, count: usize) -> usize {
        let step = self.step();
        // Turning a negative number into a usize gives zero, which is the nearest cell.
        let column = ((pos.x / step.x) as usize).min(self.columns - 1);
        let row = (pos.y / step.y) as usize;
        (row * self.columns + column).min(count.saturating_sub(1))
    }

    pub fn height(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns);
        (rows as f32 * self.step().y - GAP).max(0.0)
    }

    fn step(&self) -> Vec2 {
        self.size + vec2(GAP, GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_width_with_columns() {
        let size = vec2(100.0, 150.0);

        assert_eq!(Cells::fit(324.0, size).columns, 3);
        assert_eq!(Cells::fit(323.0, size).columns, 2);
        assert_eq!(Cells::fit(10.0, size).columns, 1);
    }

    #[test]
    fn finds_the_cell_under_a_position() {
        let cells = Cells::fit(324.0, vec2(100.0, 150.0));

        for index in 0..7 {
            assert_eq!(cells.index_at(cells.rect(index).center(), 7), index);
        }
        assert_eq!(cells.index_at(pos2(-50.0, -50.0), 7), 0);
        assert_eq!(cells.index_at(pos2(900.0, 10.0), 7), 2, "right of the first row");
        assert_eq!(cells.index_at(pos2(900.0, 9000.0), 7), 6, "below everything");
    }
}
