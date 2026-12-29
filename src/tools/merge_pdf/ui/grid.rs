//! The PDFs in order: each one a page that can be skimmed, opened and dragged into place.

use std::path::PathBuf;

use eframe::egui::{
    self, CursorIcon, FontId, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
    vec2,
};

use super::cells::{Cells, page_tile};
use super::paper::{paint_problem, paint_shadow, paint_tile};
use super::{count_text, problem_text};
use crate::theme::{self, COLORS, icon};
use crate::tools::merge_pdf::files::{FileId, PdfFile};
use crate::tools::merge_pdf::previews::{Detail, Picture, Previews};
use crate::tools::merge_pdf::render::OpenProblem;

const MARGIN: f32 = 24.0;
/// Enough for the outline of the first row.
const TOP_MARGIN: f32 = 4.0;
const SELECTED_OUTLINE: f32 = 3.0;
/// How long cards take to slide to a new place.
const SLIDE_SECONDS: f32 = 0.16;
/// Dragging this close to the top or bottom edge scrolls the grid.
const SCROLL_EDGE: f32 = 48.0;
const SCROLL_SPEED: f32 = 700.0;

pub enum Action {
    Select { file: FileId, page: usize },
    Look { file: FileId, page: usize },
    Move { file: FileId, to: usize },
    Remove(FileId),
    ShowInFolder(PathBuf),
}

#[derive(Default)]
pub struct Grid {
    drag: Option<Drag>,
    /// How the cards were laid out last time, to tell a new order from a new window size.
    cells: Option<Cells>,
    /// The card that should get the keyboard focus once it is drawn.
    focus_next: Option<FileId>,
}

struct Drag {
    file: FileId,
    /// The place the file would get if it were dropped now.
    to: usize,
    /// From the pointer to the corner of the card.
    grip: Vec2,
}

/// What every card needs to know to draw itself.
struct Table<'a> {
    files: &'a [PdfFile],
    cells: Cells,
    origin: Pos2,
    slide_seconds: f32,
    selected: Option<FileId>,
    editable: bool,
}

impl Grid {
    pub fn focus(&mut self, file: FileId) {
        self.focus_next = Some(file);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        files: &[PdfFile],
        previews: &mut Previews,
        card_width: f32,
        selected: Option<FileId>,
        editable: bool,
    ) -> Option<Action> {
        let cells = Cells::fit(ui.available_width() - 2.0 * MARGIN, card_width);
        let same_layout = self.cells.replace(cells) == Some(cells);
        let slide_seconds = if same_layout { SLIDE_SECONDS } else { 0.0 };
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let height = cells.height(files.len()) + TOP_MARGIN + MARGIN;
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let origin = area.min + vec2(MARGIN, TOP_MARGIN);
                let table = Table { files, cells, origin, slide_seconds, selected, editable };
                self.follow_pointer(ui, &table);
                let mut action = None;
                for (index, file) in self.shown_order(files).into_iter().enumerate() {
                    action = more_urgent(action, self.card(ui, &table, previews, file, index));
                }
                self.paint_dragged(ui, files, previews, cells.size());
                // After the cards, so the focus arrives next frame. Now, this key press would move it on.
                if arrow_without_focus(ui) {
                    self.focus_next = files.first().map(|file| file.id);
                    ui.ctx().request_repaint();
                }
                action
            })
            .inner
    }

    /// The order the files would have if the dragged one were dropped now.
    fn shown_order<'a>(&self, files: &'a [PdfFile]) -> Vec<&'a PdfFile> {
        let mut order: Vec<&PdfFile> = files.iter().collect();
        if let Some(drag) = &self.drag
            && let Some(from) = files.iter().position(|file| file.id == drag.file)
        {
            let file = order.remove(from);
            order.insert(drag.to.min(order.len()), file);
        }
        order
    }

    fn follow_pointer(&mut self, ui: &egui::Ui, table: &Table) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let still_listed = table.files.iter().any(|file| file.id == drag.file);
        if !still_listed || !table.editable || ui.input(|input| input.key_pressed(Key::Escape)) {
            self.drag = None;
            return;
        }
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        drag.to = table.cells.index_at(pointer - table.origin.to_vec2(), table.files.len());
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        scroll_near_edge(ui, pointer);
    }

    fn card(
        &mut self,
        ui: &mut egui::Ui,
        table: &Table,
        previews: &mut Previews,
        file: &PdfFile,
        index: usize,
    ) -> Option<Action> {
        let id = ui.scope_id().with(file.id);
        let place = table.cells.rect(index).min;
        let slide =
            |axis: &str, value| ui.ctx().animate_value_with_time(id.with(axis), value, table.slide_seconds);
        let corner = table.origin + vec2(slide("x", place.x), slide("y", place.y));
        let rect = Rect::from_min_size(corner, table.cells.rect(index).size());

        let response = ui.interact(rect, id, Sense::click_and_drag());
        let count = previews.page_count(file);
        response.widget_info(|| {
            let label = format!("{}. {}, {}", index + 1, file.name(), count_text(count));
            egui::WidgetInfo::labeled(egui::Role::Button, true, label)
        });
        let pointed_at = self.drag.is_none() && ui.rect_contains_pointer(rect);
        let skimmed = if pointed_at { skimmed_page(ui, rect, count) } else { None };
        let action = self.card_input(ui, table, &response, file, index, skimmed.unwrap_or(0));
        if !ui.is_rect_visible(rect) {
            return action;
        }
        if self.drag.as_ref().is_some_and(|drag| drag.file == file.id) {
            paint_open_place(ui, rect);
            return action;
        }
        let outline = if response.has_focus() || table.selected == Some(file.id) {
            Stroke::new(SELECTED_OUTLINE, COLORS.accent)
        } else {
            Stroke::new(1.0, if pointed_at { COLORS.field } else { COLORS.line })
        };
        paint_document(ui.painter(), page_tile(rect), previews, file, skimmed.unwrap_or(0), outline);
        paint_caption(ui, rect, file, count, skimmed);
        if pointed_at { remove_button(ui, rect, file, table.editable).or(action) } else { action }
    }

    /// Clicks, drags and keys that are meant for one card.
    fn card_input(
        &mut self,
        ui: &egui::Ui,
        table: &Table,
        response: &egui::Response,
        file: &PdfFile,
        index: usize,
        page: usize,
    ) -> Option<Action> {
        if self.focus_next == Some(file.id) {
            self.focus_next = None;
            response.request_focus();
        }
        if response.gained_focus() {
            ui.scroll_to_rect(response.rect, None);
        }
        if table.editable && response.drag_started_by(egui::PointerButton::Primary) {
            response.request_focus();
            let pressed_at = ui.input(|input| input.pointer.press_origin()).unwrap_or(response.rect.min);
            self.drag = Some(Drag { file: file.id, to: index, grip: response.rect.min - pressed_at });
        }
        if response.drag_stopped() {
            return self.drag.take().map(|drag| Action::Move { file: drag.file, to: drag.to });
        }
        let clicked_with_mouse = response.clicked_by(egui::PointerButton::Primary);
        if clicked_with_mouse {
            response.request_focus();
        }
        if response.double_clicked() || (response.clicked() && !clicked_with_mouse) {
            return Some(Action::Look { file: file.id, page });
        }
        if clicked_with_mouse {
            return Some(Action::Select { file: file.id, page });
        }
        let from_focus = (response.gained_focus() && table.selected != Some(file.id))
            .then_some(Action::Select { file: file.id, page: 0 });
        let from_menu = card_menu(response, table, file, index);
        let from_keys =
            if response.has_focus() && table.editable { card_keys(ui, table, file, index) } else { None };
        if let Some(Action::Remove(_)) = from_keys {
            let neighbour = table.files.get(index + 1).or_else(|| table.files.get(index.checked_sub(1)?));
            self.focus_next = neighbour.map(|file| file.id);
        }
        from_menu.or(from_keys).or(from_focus)
    }

    fn paint_dragged(&self, ui: &egui::Ui, files: &[PdfFile], previews: &mut Previews, size: Vec2) {
        let Some(drag) = &self.drag else {
            return;
        };
        let file = files.iter().find(|file| file.id == drag.file);
        let pointer = ui.input(|input| input.pointer.latest_pos());
        if let (Some(file), Some(pointer)) = (file, pointer) {
            let layer = LayerId::new(Order::Tooltip, ui.scope_id().with("dragged"));
            let tile = page_tile(Rect::from_min_size(pointer + drag.grip, size));
            let painter = ui.ctx().layer_painter(layer);
            paint_shadow(&painter, tile);
            paint_document(&painter, tile, previews, file, 0, Stroke::new(1.0, COLORS.line));
        }
    }
}

/// When two cards ask for something at once, a selection gives way: removing a card, for example, also
/// moves the focus to the next one, which then wants to be selected.
fn more_urgent(first: Option<Action>, second: Option<Action>) -> Option<Action> {
    match first {
        None | Some(Action::Select { .. }) => second.or(first),
        Some(_) => first,
    }
}

fn scroll_near_edge(ui: &egui::Ui, pointer: Pos2) {
    let visible = ui.clip_rect();
    let above = (visible.top() + SCROLL_EDGE - pointer.y).max(0.0);
    let below = (pointer.y - (visible.bottom() - SCROLL_EDGE)).max(0.0);
    let strength = (above - below).clamp(-SCROLL_EDGE, SCROLL_EDGE) / SCROLL_EDGE;
    if strength != 0.0 {
        let seconds = ui.input(|input| input.stable_dt.min(0.1));
        ui.scroll_with_delta(vec2(0.0, strength * SCROLL_SPEED * seconds));
        ui.ctx().request_repaint();
    }
}

/// Moving the pointer across a card leafs through its pages, first to last.
fn skimmed_page(ui: &egui::Ui, card: Rect, count: Option<Result<usize, OpenProblem>>) -> Option<usize> {
    let count = count?.ok().filter(|count| *count > 1)?;
    let area = page_tile(card);
    let pointer = ui.input(|input| input.pointer.latest_pos()).filter(|pos| area.contains(*pos))?;
    let across = (pointer.x - area.left()) / area.width();
    Some(((across * count as f32) as usize).min(count - 1))
}

/// Arrow keys move between cards once one has the focus. The first press gets them started.
fn arrow_without_focus(ui: &egui::Ui) -> bool {
    const ARROWS: [Key; 4] = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];
    let nothing_focused = ui.memory(|memory| memory.focused().is_none());
    nothing_focused && ui.input(|input| ARROWS.iter().any(|key| input.key_pressed(*key)))
}

fn card_keys(ui: &egui::Ui, table: &Table, file: &PdfFile, index: usize) -> Option<Action> {
    let columns = table.cells.columns;
    let last = table.files.len() - 1;
    ui.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Delete) {
            return Some(Action::Remove(file.id));
        }
        [
            (Key::ArrowLeft, index.saturating_sub(1)),
            (Key::ArrowRight, (index + 1).min(last)),
            (Key::ArrowUp, index.checked_sub(columns).unwrap_or(index)),
            (Key::ArrowDown, if index + columns <= last { index + columns } else { index }),
        ]
        .into_iter()
        .find(|(key, _)| input.consume_key(Modifiers::ALT, *key))
        .map(|(_, to)| Action::Move { file: file.id, to })
    })
}

fn card_menu(response: &egui::Response, table: &Table, file: &PdfFile, index: usize) -> Option<Action> {
    let mut action = None;
    let last = table.files.len() - 1;
    response.context_menu(|ui| {
        ui.set_min_width(180.0);
        if ui.button("Look inside").clicked() {
            action = Some(Action::Look { file: file.id, page: 0 });
        }
        if ui.button("Show in folder").clicked() {
            action = Some(Action::ShowInFolder(file.path.clone()));
        }
        ui.separator();
        if ui.add_enabled(table.editable && index > 0, egui::Button::new("Move to start")).clicked() {
            action = Some(Action::Move { file: file.id, to: 0 });
        }
        if ui.add_enabled(table.editable && index < last, egui::Button::new("Move to end")).clicked() {
            action = Some(Action::Move { file: file.id, to: last });
        }
        if ui.add_enabled(table.editable, egui::Button::new("Remove")).clicked() {
            action = Some(Action::Remove(file.id));
        }
    });
    action
}

/// A way to take a PDF off the list, on the card under the pointer.
fn remove_button(ui: &mut egui::Ui, card: Rect, file: &PdfFile, editable: bool) -> Option<Action> {
    let rect = Rect::from_min_size(card.right_top() + vec2(-34.0, 6.0), Vec2::splat(28.0));
    let place = egui::UiBuilder::new()
        .id_salt((file.id, "remove"))
        .max_rect(rect)
        .layout(egui::Layout::top_down(egui::Align::Center));
    let button = ui
        .scope_builder(place, |ui| theme::floating_button(ui, icon::CLOSE, "Remove from the list", editable));
    button.inner.clicked().then_some(Action::Remove(file.id))
}

/// The gap that opens where the dragged file would land.
fn paint_open_place(ui: &egui::Ui, card: Rect) {
    let outline = Stroke::new(2.0, COLORS.accent);
    ui.painter().rect(page_tile(card), theme::RADIUS, COLORS.tint, outline, StrokeKind::Inside);
}

fn paint_document(
    painter: &egui::Painter,
    tile: Rect,
    previews: &mut Previews,
    file: &PdfFile,
    page: usize,
    outline: Stroke,
) {
    if let Some(Err(problem)) = previews.page_count(file) {
        paint_tile(painter, tile, None, outline);
        let (icon, message) = problem_text(problem);
        paint_problem(painter, tile, icon, message);
        return;
    }
    match previews.picture(file, page, Detail::Thumbnail) {
        Picture::Ready(texture) => paint_tile(painter, tile, Some(&texture), outline),
        Picture::Loading => paint_tile(painter, tile, None, outline),
        Picture::Failed => {
            paint_tile(painter, tile, None, outline);
            paint_problem(painter, tile, icon::WARNING, "No preview");
        }
    }
}

/// The name, and under it the number of pages in smaller grey text.
fn paint_caption(
    ui: &egui::Ui,
    card: Rect,
    file: &PdfFile,
    count: Option<Result<usize, OpenProblem>>,
    skimmed: Option<usize>,
) {
    let tile = page_tile(card);
    let corner = tile.left_bottom() + vec2(2.0, 8.0);
    let name = theme::one_line(ui, &file.name(), FontId::proportional(13.0), COLORS.ink, tile.width() - 4.0);
    let below_name = name.size().y;
    ui.painter().galley(corner, name, COLORS.ink);
    let pages = match (skimmed, count) {
        (Some(page), Some(Ok(count))) => format!("Page {} of {count}", page + 1),
        _ => count_text(count),
    };
    let color = if matches!(count, Some(Err(_))) { COLORS.warning } else { COLORS.muted };
    let pages = ui.painter().layout_no_wrap(pages, FontId::proportional(12.0), color);
    ui.painter().galley(corner + vec2(0.0, below_name + 2.0), pages, color);
}
