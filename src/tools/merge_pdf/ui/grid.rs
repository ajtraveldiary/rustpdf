//! The table: every PDF as a stack of paper that can be skimmed, opened and dragged into place.

use std::path::PathBuf;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense,
    Stroke, StrokeKind, Vec2, pos2, vec2,
};

use super::cells::Cells;
use super::page_count_text;
use super::paper::{paint_problem, paint_stack, sheets_below};
use crate::theme::{self, Palette, icon};
use crate::tools::merge_pdf::files::{FileId, PdfFile};
use crate::tools::merge_pdf::previews::{Detail, Picture, Previews};
use crate::tools::merge_pdf::render::OpenProblem;

const TABLE_MARGIN: f32 = 20.0;
const CARD_PADDING: f32 = 12.0;
const CAPTION_HEIGHT: f32 = 62.0;
const NAME_ROWS: usize = 2;
/// Height over width of the space for a page. Tall enough for a portrait stack.
const PAGE_SPACE_RATIO: f32 = 1.2;
/// How long cards take to slide to a new place.
const SLIDE_SECONDS: f32 = 0.16;
/// Dragging this close to the top or bottom edge scrolls the table.
const SCROLL_EDGE: f32 = 48.0;
const SCROLL_SPEED: f32 = 700.0;

pub enum Action {
    Look(FileId),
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
        editable: bool,
    ) -> Option<Action> {
        let size = vec2(card_width, page_space(card_width).y + 2.0 * CARD_PADDING + CAPTION_HEIGHT);
        let cells = Cells::fit(ui.available_width() - 2.0 * TABLE_MARGIN, size);
        let same_layout = self.cells.replace(cells) == Some(cells);
        let slide_seconds = if same_layout { SLIDE_SECONDS } else { 0.0 };
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let height = cells.height(files.len()) + 2.0 * TABLE_MARGIN;
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let origin = area.min + Vec2::splat(TABLE_MARGIN);
                let table = Table { files, cells, origin, slide_seconds, editable };
                self.follow_pointer(ui, &table);
                let mut action = None;
                for (index, file) in self.shown_order(files).into_iter().enumerate() {
                    action = self.card(ui, &table, previews, file, index).or(action);
                }
                self.paint_dragged(ui, files, previews, size);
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
        let action = self.card_input(ui, table, &response, file, index);
        if !ui.is_rect_visible(rect) {
            return action;
        }
        if self.drag.as_ref().is_some_and(|drag| drag.file == file.id) {
            paint_open_place(ui, rect);
            return action;
        }
        let pointed_at = self.drag.is_none() && ui.rect_contains_pointer(rect);
        paint_backdrop(ui, rect, response.has_focus(), pointed_at);
        let skimmed = if pointed_at { skimmed_page(ui, rect, count) } else { None };
        let sheet =
            paint_document(ui.painter(), theme::palette(ui), rect, previews, file, skimmed.unwrap_or(0));
        paint_caption(ui, rect, file, index, count, skimmed);
        if let (Some(page), Some(Ok(count))) = (skimmed, count) {
            paint_skim_mark(ui, sheet, page, count);
        }
        if pointed_at { card_buttons(ui, rect, file, table.editable).or(action) } else { action }
    }

    /// Clicks, drags and keys that are meant for one card.
    fn card_input(
        &mut self,
        ui: &egui::Ui,
        table: &Table,
        response: &egui::Response,
        file: &PdfFile,
        index: usize,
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
            return Some(Action::Look(file.id));
        }
        let from_menu = card_menu(response, table, file, index);
        let from_keys =
            if response.has_focus() && table.editable { card_keys(ui, table, file, index) } else { None };
        if let Some(Action::Remove(_)) = from_keys {
            let neighbour = table.files.get(index + 1).or_else(|| table.files.get(index.checked_sub(1)?));
            self.focus_next = neighbour.map(|file| file.id);
        }
        from_menu.or(from_keys)
    }

    fn paint_dragged(&self, ui: &egui::Ui, files: &[PdfFile], previews: &mut Previews, size: Vec2) {
        let Some(drag) = &self.drag else {
            return;
        };
        let file = files.iter().find(|file| file.id == drag.file);
        let pointer = ui.input(|input| input.pointer.latest_pos());
        if let (Some(file), Some(pointer)) = (file, pointer) {
            let layer = LayerId::new(Order::Tooltip, ui.scope_id().with("dragged"));
            let rect = Rect::from_min_size(pointer + drag.grip, size);
            paint_document(&ui.ctx().layer_painter(layer), theme::palette(ui), rect, previews, file, 0);
        }
    }
}

fn page_space(card_width: f32) -> Vec2 {
    let width = card_width - 2.0 * CARD_PADDING;
    vec2(width, width * PAGE_SPACE_RATIO)
}

fn page_area(card: Rect) -> Rect {
    Rect::from_min_size(card.min + Vec2::splat(CARD_PADDING), page_space(card.width()))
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
    let area = page_area(card);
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
            action = Some(Action::Look(file.id));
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

/// Buttons that appear on the card under the pointer.
fn card_buttons(ui: &mut egui::Ui, card: Rect, file: &PdfFile, editable: bool) -> Option<Action> {
    let mut action = None;
    let corner = card.right_top() + vec2(-6.0, 6.0);
    let size = vec2(theme::BUTTON_HEIGHT, 2.0 * theme::BUTTON_HEIGHT + 4.0);
    let rect = Rect::from_min_max(pos2(corner.x - size.x, corner.y), pos2(corner.x, corner.y + size.y));
    ui.scope_builder(egui::UiBuilder::new().id_salt((file.id, "buttons")).max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if theme::icon_button(ui, icon::CLOSE, "Remove from the list", editable).clicked() {
            action = Some(Action::Remove(file.id));
        }
        if theme::icon_button(ui, icon::LOOK, "Look inside", true).clicked() {
            action = Some(Action::Look(file.id));
        }
    });
    action
}

fn paint_backdrop(ui: &egui::Ui, card: Rect, focused: bool, pointed_at: bool) {
    let colors = theme::palette(ui);
    let radius = CornerRadius::same(theme::RADIUS);
    if focused {
        let ring = Stroke::new(2.0, colors.accent);
        ui.painter().rect(card, radius, colors.surface, ring, StrokeKind::Inside);
    } else if pointed_at {
        ui.painter().rect_filled(card, radius, colors.hover);
    }
}

/// The gap that opens where the dragged file would land.
fn paint_open_place(ui: &egui::Ui, card: Rect) {
    let colors = theme::palette(ui);
    let fill = colors.accent.gamma_multiply(0.10);
    ui.painter().rect(card, theme::RADIUS, fill, Stroke::new(2.0, colors.accent), StrokeKind::Inside);
}

/// Paints one page on top of its stack. Returns where that page is.
fn paint_document(
    painter: &egui::Painter,
    colors: &Palette,
    card: Rect,
    previews: &mut Previews,
    file: &PdfFile,
    page: usize,
) -> Rect {
    let count = previews.page_count(file);
    let below = count.and_then(Result::ok).map_or(0, sheets_below);
    if let Some(Err(problem)) = count {
        let sheet = paint_stack(painter, page_area(card), None, 0, colors);
        let (icon, message) = match problem {
            OpenProblem::Locked => (icon::LOCK, "Needs a password"),
            OpenProblem::Unreadable => (icon::WARNING, "Can't be opened"),
        };
        paint_problem(painter, sheet, icon, message);
        return sheet;
    }
    match previews.picture(file, page, Detail::Thumbnail) {
        Picture::Ready(texture) => paint_stack(painter, page_area(card), Some(&texture), below, colors),
        Picture::Loading => paint_stack(painter, page_area(card), None, below, colors),
        Picture::Failed => {
            let sheet = paint_stack(painter, page_area(card), None, below, colors);
            paint_problem(painter, sheet, icon::WARNING, "No preview");
            sheet
        }
    }
}

fn paint_caption(
    ui: &egui::Ui,
    card: Rect,
    file: &PdfFile,
    index: usize,
    count: Option<Result<usize, OpenProblem>>,
    skimmed: Option<usize>,
) {
    let colors = theme::palette(ui);
    let corner = pos2(card.left() + CARD_PADDING, card.bottom() - CAPTION_HEIGHT);
    let number = ui.painter().layout_no_wrap((index + 1).to_string(), theme::semibold(14.0), colors.accent);
    let indent = number.size().x + 8.0;
    ui.painter().galley(corner, number, colors.accent);

    let width = card.width() - 2.0 * CARD_PADDING - indent;
    let mut job = LayoutJob::simple(file.name(), FontId::proportional(14.0), colors.ink, width);
    job.wrap = TextWrapping { max_width: width, max_rows: NAME_ROWS, ..Default::default() };
    let name = ui.painter().layout_job(job);
    let below_name = name.size().y;
    ui.painter().galley(corner + vec2(indent, 0.0), name, colors.ink);

    let pages = match (skimmed, count) {
        (Some(page), Some(Ok(count))) => format!("Page {} of {count}", page + 1),
        _ => count_text(count),
    };
    let color = if skimmed.is_some() { colors.accent } else { colors.muted };
    let pages = ui.painter().layout_no_wrap(pages, FontId::proportional(12.0), color);
    ui.painter().galley(corner + vec2(indent, below_name + 1.0), pages, Color32::PLACEHOLDER);
}

/// A line under the page that shows how far into the document the pointer is.
fn paint_skim_mark(ui: &egui::Ui, sheet: Rect, page: usize, count: usize) {
    let colors = theme::palette(ui);
    let track = Rect::from_min_size(sheet.left_bottom() + vec2(0.0, 4.0), vec2(sheet.width(), 3.0));
    let done = track.width() * (page + 1) as f32 / count as f32;
    ui.painter().rect_filled(track, 1.5, colors.line);
    ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(done, track.height())), 1.5, colors.accent);
}

fn count_text(count: Option<Result<usize, OpenProblem>>) -> String {
    match count {
        None => "Reading…".to_string(),
        Some(Ok(count)) => page_count_text(count),
        Some(Err(OpenProblem::Locked)) => "Locked".to_string(),
        Some(Err(OpenProblem::Unreadable)) => "Damaged or missing".to_string(),
    }
}
