//! The selected file, one page at a time, beside the grid.

use eframe::egui::{self, Rect, Sense, pos2};

use super::files::{FileId, InputFile};
use super::paper::{A4_RATIO, paint_problem, paint_sharp_page, paint_tile};
use super::previews::Previews;
use super::{count_text, problem_text};
use crate::pdf::{PageChoice, Turn};
use crate::theme::{self, COLORS, icon};

#[derive(Default)]
pub struct Preview {
    selected: Option<FileId>,
    page: usize,
}

impl Preview {
    pub fn selected(&self) -> Option<FileId> {
        self.selected
    }

    pub fn select(&mut self, file: FileId, page: usize) {
        self.selected = Some(file);
        self.page = page;
    }

    /// Selects another file when the selected one is gone. `place` is where it was in the list.
    pub fn follow(&mut self, files: &[InputFile], place: usize) {
        if files.iter().any(|file| Some(file.id) == self.selected) {
            return;
        }
        self.selected = files.get(place).or(files.last()).map(|file| file.id);
        self.page = 0;
    }

    /// Returns the page to look at up close, once it is clicked.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        files: &[InputFile],
        previews: &mut Previews,
    ) -> Option<(FileId, usize)> {
        let place = files.iter().position(|file| Some(file.id) == self.selected)?;
        let file = &files[place];
        let count = previews.page_count(file);
        let pages = count.and_then(Result::ok).unwrap_or(1);
        if count.is_some() {
            self.page = self.page.min(pages - 1);
        }

        self.heading(ui, files, place, previews, pages);
        ui.add_space(6.0);
        let space = ui.available_rect_before_wrap();
        let height = (space.width() / A4_RATIO).min(space.height());
        let area = Rect::from_min_max(space.min, pos2(space.right(), space.top() + height)).shrink(1.0);
        if area.height() < 40.0 {
            return None;
        }
        if let Some(Err(problem)) = count {
            paint_tile(ui.painter(), area, None, (1.0, COLORS.line).into());
            let (icon, message) = problem_text(problem);
            paint_problem(ui.painter(), area, icon, message);
            return None;
        }
        let response = ui.interact(area, ui.scope_id().with("preview page"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Look inside"));
        let page = PageChoice { page: self.page, turn: Turn::default() };
        let sheet = paint_sharp_page(ui.painter(), area, egui::Align2::CENTER_TOP, previews, file, page);
        if response.has_focus() {
            let ring = (2.0, COLORS.accent);
            ui.painter().rect_stroke(sheet, theme::RADIUS, ring, egui::StrokeKind::Outside);
        }
        response.on_hover_cursor(egui::CursorIcon::ZoomIn).clicked().then_some((file.id, self.page))
    }

    /// The name of the PDF, and arrows that go through the pages of all of them, in order.
    fn heading(
        &mut self,
        ui: &mut egui::Ui,
        files: &[InputFile],
        place: usize,
        previews: &mut Previews,
        pages: usize,
    ) {
        let file = &files[place];
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Until a PDF has been read, it is not known which of its pages is the last.
            let is_read = previews.page_count(file).is_some();
            let has_next = is_read && (self.page + 1 < pages || place + 1 < files.len());
            let before = place.checked_sub(1).map(|place| &files[place]);
            let before_is_read = before.is_some_and(|before| previews.page_count(before).is_some());
            let has_previous = self.page > 0 || before_is_read;
            let next = theme::icon_button(ui, icon::NEXT, "Next page", has_next).clicked();
            let previous = theme::icon_button(ui, icon::PREVIOUS, "Previous page", has_previous).clicked();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(theme::strong(file.name(), 14.0)).wrap())
                    .on_hover_text(file.path.display().to_string());
                let text = if pages > 1 {
                    format!("Page {} of {pages}", self.page + 1)
                } else {
                    count_text(previews.page_count(file))
                };
                ui.colored_label(COLORS.muted, text);
            });
            if next {
                match files.get(place + 1) {
                    _ if self.page + 1 < pages => self.page += 1,
                    Some(following) => self.select(following.id, 0),
                    None => {}
                }
            }
            if previous && self.page > 0 {
                self.page -= 1;
            } else if previous && let Some(before) = before {
                let pages = previews.page_count(before).and_then(Result::ok).unwrap_or(1);
                self.select(before.id, pages - 1);
            }
        });
    }
}
