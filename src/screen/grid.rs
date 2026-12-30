//! Files or pages in order: each one a card that can be opened, picked, turned or dragged into place.

use std::fmt::Debug;
use std::hash::Hash;
use std::path::PathBuf;

use eframe::egui::{
    self, Color32, CursorIcon, FontId, Key, LayerId, Modifiers, Order, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2, vec2,
};

use super::cells::{Cells, page_tile};
use super::files::{FileId, InputFile};
use super::paper::{paint_problem, paint_shadow, paint_tile};
use super::previews::{Detail, Picture, Previews};
use super::{count_text, problem_text};
use crate::pdf::render::OpenProblem;
use crate::pdf::{PageChoice, Turn};
use crate::theme::{self, COLORS, icon};

const MARGIN: f32 = 24.0;
/// Enough for the outline of the first row.
const TOP_MARGIN: f32 = 4.0;
const SELECTED_OUTLINE: f32 = 3.0;
/// How long cards take to slide to a new place.
const SLIDE_SECONDS: f32 = 0.16;
/// Dragging this close to the top or bottom edge scrolls the grid.
const SCROLL_EDGE: f32 = 48.0;
const SCROLL_SPEED: f32 = 700.0;
/// How far each sheet of a stack sticks out from under the one above it.
const SHEET_OFFSET: f32 = 4.0;
const SHEETS_BELOW: u8 = 2;
const TICK_RADIUS: f32 = 12.0;
/// Narrower cards have no room for a third button beside the tick.
const THIRD_BUTTON_NEEDS: f32 = 140.0;
/// Over a page that is left out.
const LEFT_OUT: Color32 = Color32::from_rgba_premultiplied(170, 170, 170, 170);

/// One thing in the grid.
pub trait Card: Clone {
    type Id: Copy + Eq + Hash + Debug + 'static;

    fn id(&self) -> Self::Id;
    fn name(&self) -> String;
    fn file(&self) -> &InputFile;
    /// The page to show, unless the pointer picks another.
    fn page(&self) -> PageChoice;
    /// Whether the card stands for a whole file, whose pages can be skimmed.
    fn is_whole_file(&self) -> bool;
    /// The name of the button that takes it out of the grid.
    fn remove_label(&self) -> String;
}

impl Card for InputFile {
    type Id = FileId;

    fn id(&self) -> FileId {
        self.id
    }

    fn name(&self) -> String {
        self.name()
    }

    fn file(&self) -> &InputFile {
        self
    }

    fn page(&self) -> PageChoice {
        PageChoice { page: 0, turn: Turn::default() }
    }

    fn is_whole_file(&self) -> bool {
        true
    }

    fn remove_label(&self) -> String {
        format!("Remove {} from the list", self.name())
    }
}

/// What can be done with the cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only looked at.
    Look,
    /// Clicked to pick them or not.
    Pick,
    /// Moved and removed, and turned if they are pages.
    Arrange,
    /// Both. Clicking a whole file turns it into pages.
    PickAndArrange,
}

impl Mode {
    fn arranges(self) -> bool {
        matches!(self, Self::Arrange | Self::PickAndArrange)
    }

    fn picks(self) -> bool {
        matches!(self, Self::Pick | Self::PickAndArrange)
    }
}

pub enum Action<I> {
    Select {
        card: I,
        page: usize,
    },
    Look {
        card: I,
        page: usize,
    },
    Move {
        card: I,
        to: usize,
    },
    Remove(I),
    TurnRight(I),
    TurnLeft(I),
    /// Turn a whole file into its pages.
    Spread(I),
    ShowInFolder(PathBuf),
}

pub struct Grid<I> {
    drag: Option<Drag<I>>,
    /// How the cards were laid out last time, to tell a new order from a new window size.
    cells: Option<Cells>,
    /// The card that should get the keyboard focus once it is drawn.
    focus_next: Option<I>,
}

impl<I> Default for Grid<I> {
    fn default() -> Self {
        Self { drag: None, cells: None, focus_next: None }
    }
}

struct Drag<I> {
    card: I,
    /// The place the card would get if it were dropped now.
    to: usize,
    /// From the pointer to the corner of the card.
    grip: Vec2,
}

/// What to show in the grid.
pub struct Contents<'a, C: Card> {
    pub cards: &'a [C],
    pub card_width: f32,
    pub mode: Mode,
    /// Whether anything may be changed now.
    pub editable: bool,
    /// Whether a card is selected or picked.
    pub is_marked: &'a dyn Fn(C::Id) -> bool,
    /// The small text under the name of the card at a place.
    pub note: &'a dyn Fn(usize) -> String,
}

/// What every card needs to know to draw itself.
struct Table<'a, C: Card> {
    contents: &'a Contents<'a, C>,
    cells: Cells,
    origin: Pos2,
    slide_seconds: f32,
}

impl<C: Card> Table<'_, C> {
    fn can_arrange(&self) -> bool {
        self.contents.editable && self.contents.mode.arranges()
    }
}

impl<I: Copy + Eq + Hash + Debug + 'static> Grid<I> {
    pub fn focus(&mut self, card: I) {
        self.focus_next = Some(card);
    }

    pub fn show<C: Card<Id = I>>(
        &mut self,
        ui: &mut egui::Ui,
        contents: &Contents<C>,
        previews: &mut Previews,
    ) -> Option<Action<I>> {
        let cards = contents.cards;
        let cells = Cells::fit(ui.available_width() - 2.0 * MARGIN, contents.card_width);
        let same_layout = self.cells.replace(cells) == Some(cells);
        let slide_seconds = if same_layout { SLIDE_SECONDS } else { 0.0 };
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let height = cells.height(cards.len()) + TOP_MARGIN + MARGIN;
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let origin = area.min + vec2(MARGIN, TOP_MARGIN);
                let table = Table { contents, cells, origin, slide_seconds };
                self.follow_pointer(ui, &table);
                let mut action = None;
                for (index, card) in self.shown_order(cards).into_iter().enumerate() {
                    action = more_urgent(action, self.card(ui, &table, previews, card, index));
                }
                self.paint_dragged(ui, cards, previews, cells.size());
                // After the cards, so the focus arrives next frame. Now, this key press would move it on.
                if arrow_without_focus(ui) {
                    self.focus_next = cards.first().map(Card::id);
                    ui.ctx().request_repaint();
                }
                action
            })
            .inner
    }

    /// The order the cards would have if the dragged one were dropped now.
    fn shown_order<'a, C: Card<Id = I>>(&self, cards: &'a [C]) -> Vec<&'a C> {
        let mut order: Vec<&C> = cards.iter().collect();
        if let Some(drag) = &self.drag
            && let Some(from) = cards.iter().position(|card| card.id() == drag.card)
        {
            let card = order.remove(from);
            order.insert(drag.to.min(order.len()), card);
        }
        order
    }

    fn follow_pointer<C: Card<Id = I>>(&mut self, ui: &egui::Ui, table: &Table<C>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        let still_listed = table.contents.cards.iter().any(|card| card.id() == drag.card);
        if !still_listed || !table.can_arrange() || ui.input(|input| input.key_pressed(Key::Escape)) {
            self.drag = None;
            return;
        }
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        drag.to = table.cells.index_at(pointer - table.origin.to_vec2(), table.contents.cards.len());
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        scroll_near_edge(ui, pointer);
    }

    fn card<C: Card<Id = I>>(
        &mut self,
        ui: &mut egui::Ui,
        table: &Table<C>,
        previews: &mut Previews,
        card: &C,
        index: usize,
    ) -> Option<Action<I>> {
        let id = ui.scope_id().with(card.id());
        let place = table.cells.rect(index).min;
        let slide =
            |axis: &str, value| ui.ctx().animate_value_with_time(id.with(axis), value, table.slide_seconds);
        let corner = table.origin + vec2(slide("x", place.x), slide("y", place.y));
        let rect = Rect::from_min_size(corner, table.cells.rect(index).size());

        let response = ui.interact(rect, id, Sense::click_and_drag());
        let count = previews.page_count(card.file());
        let marked = (table.contents.is_marked)(card.id());
        response.widget_info(|| spoken(table, card, index, count));
        let pointed_at = self.drag.is_none() && ui.rect_contains_pointer(rect);
        let skimmed = if pointed_at && card.is_whole_file() { skimmed_page(ui, rect, count) } else { None };
        let shown = skimmed.map_or(card.page(), |page| PageChoice { page, ..card.page() });
        let action = self.card_input(ui, table, &response, card, index, shown.page);
        if !ui.is_rect_visible(rect) {
            return action;
        }
        if self.drag.as_ref().is_some_and(|drag| drag.card == card.id()) {
            paint_open_place(ui, rect);
            return action;
        }
        // Where most cards are picked, an outline around all of them would only be in the way.
        let outlined = marked && table.contents.mode != Mode::PickAndArrange;
        let outline = if response.has_focus() || outlined {
            Stroke::new(SELECTED_OUTLINE, COLORS.accent)
        } else {
            Stroke::new(1.0, if pointed_at { COLORS.field } else { COLORS.line })
        };
        let is_stack = table.contents.mode == Mode::PickAndArrange && card.is_whole_file();
        let tile = if is_stack { paint_sheets_below(ui.painter(), page_tile(rect)) } else { page_tile(rect) };
        paint_document(ui.painter(), tile, previews, card.file(), shown, outline);
        if card.is_whole_file() {
            let (color, pages) = match (skimmed, count) {
                (Some(page), Some(Ok(count))) => (COLORS.muted, format!("Page {} of {count}", page + 1)),
                (_, Some(Err(_))) => (COLORS.warning, count_text(count)),
                _ => (COLORS.muted, count_text(count)),
            };
            paint_caption(ui, rect, &card.name(), &pages, color);
        } else {
            paint_caption(ui, rect, &card.name(), &(table.contents.note)(index), COLORS.muted);
        }
        if table.contents.mode == Mode::PickAndArrange && !marked {
            ui.painter().rect_filled(tile, theme::RADIUS, LEFT_OUT);
        }
        if table.contents.mode.picks() {
            paint_check(ui, tile, marked);
        }
        let ticked = if is_stack { stack_tick(ui, tile, table, card, marked) } else { None };
        ticked.or(corner_buttons(ui, rect, table, card)).or(action)
    }

    /// Clicks, drags and keys that are meant for one card.
    fn card_input<C: Card<Id = I>>(
        &mut self,
        ui: &egui::Ui,
        table: &Table<C>,
        response: &egui::Response,
        card: &C,
        index: usize,
        page: usize,
    ) -> Option<Action<I>> {
        let id = card.id();
        if self.focus_next == Some(id) {
            self.focus_next = None;
            response.request_focus();
        }
        if response.gained_focus() {
            ui.scroll_to_rect(response.rect, None);
        }
        if table.can_arrange() && response.drag_started_by(egui::PointerButton::Primary) {
            response.request_focus();
            let pressed_at = ui.input(|input| input.pointer.press_origin()).unwrap_or(response.rect.min);
            self.drag = Some(Drag { card: id, to: index, grip: response.rect.min - pressed_at });
        }
        if response.drag_stopped() {
            return self.drag.take().map(|drag| Action::Move { card: drag.card, to: drag.to });
        }
        let clicked_with_mouse = response.clicked_by(egui::PointerButton::Primary);
        if clicked_with_mouse {
            response.request_focus();
        }
        let picks = table.contents.mode.picks();
        if picks && response.clicked() {
            let is_stack = table.contents.mode == Mode::PickAndArrange && card.is_whole_file();
            let action = if is_stack { Action::Spread(id) } else { Action::Select { card: id, page } };
            return table.contents.editable.then_some(action);
        }
        if response.double_clicked() || (response.clicked() && !clicked_with_mouse) {
            return Some(Action::Look { card: id, page });
        }
        if clicked_with_mouse {
            return Some(Action::Select { card: id, page });
        }
        let newly_focused = !picks && response.gained_focus() && !(table.contents.is_marked)(id);
        let from_focus = newly_focused.then_some(Action::Select { card: id, page: 0 });
        card_menu(response, table, card, index).or(self.keys(ui, table, response, id, index)).or(from_focus)
    }

    fn keys<C: Card<Id = I>>(
        &mut self,
        ui: &egui::Ui,
        table: &Table<C>,
        response: &egui::Response,
        id: I,
        index: usize,
    ) -> Option<Action<I>> {
        let from_keys =
            if response.has_focus() && table.can_arrange() { card_keys(ui, table, id, index) } else { None };
        if let Some(Action::Remove(_)) = from_keys {
            let cards = table.contents.cards;
            let neighbour = cards.get(index + 1).or_else(|| cards.get(index.checked_sub(1)?));
            self.focus_next = neighbour.map(Card::id);
        }
        from_keys
    }

    fn paint_dragged<C: Card<Id = I>>(
        &self,
        ui: &egui::Ui,
        cards: &[C],
        previews: &mut Previews,
        size: Vec2,
    ) {
        let Some(drag) = &self.drag else {
            return;
        };
        let card = cards.iter().find(|card| card.id() == drag.card);
        let pointer = ui.input(|input| input.pointer.latest_pos());
        if let (Some(card), Some(pointer)) = (card, pointer) {
            let layer = LayerId::new(Order::Tooltip, ui.scope_id().with("dragged"));
            let tile = page_tile(Rect::from_min_size(pointer + drag.grip, size));
            let painter = ui.ctx().layer_painter(layer);
            paint_shadow(&painter, tile);
            paint_document(&painter, tile, previews, card.file(), card.page(), Stroke::new(1.0, COLORS.line));
        }
    }
}

/// What a screen reader says for a card.
fn spoken<C: Card>(
    table: &Table<C>,
    card: &C,
    index: usize,
    count: Option<Result<usize, OpenProblem>>,
) -> egui::WidgetInfo {
    let note = if card.is_whole_file() { count_text(count) } else { (table.contents.note)(index) };
    let label = format!("{}. {}", index + 1, card.name());
    let label = if note.is_empty() { label } else { format!("{label}, {note}") };
    match table.contents.mode {
        Mode::Pick => {
            let marked = (table.contents.is_marked)(card.id());
            egui::WidgetInfo::selected(egui::Role::Button, true, marked, label)
        }
        Mode::PickAndArrange if !card.is_whole_file() => {
            let marked = (table.contents.is_marked)(card.id());
            egui::WidgetInfo::selected(egui::Role::Button, true, marked, label)
        }
        Mode::Look | Mode::Arrange | Mode::PickAndArrange => {
            egui::WidgetInfo::labeled(egui::Role::Button, true, label)
        }
    }
}

/// When two cards ask for something at once, a selection gives way: removing a card, for example, also
/// moves the focus to the next one, which then wants to be selected.
fn more_urgent<I>(first: Option<Action<I>>, second: Option<Action<I>>) -> Option<Action<I>> {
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

fn card_keys<C: Card>(ui: &egui::Ui, table: &Table<C>, card: C::Id, index: usize) -> Option<Action<C::Id>> {
    let columns = table.cells.columns;
    let last = table.contents.cards.len() - 1;
    ui.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Delete) {
            return Some(Action::Remove(card));
        }
        [
            (Key::ArrowLeft, index.saturating_sub(1)),
            (Key::ArrowRight, (index + 1).min(last)),
            (Key::ArrowUp, index.checked_sub(columns).unwrap_or(index)),
            (Key::ArrowDown, if index + columns <= last { index + columns } else { index }),
        ]
        .into_iter()
        .find(|(key, _)| input.consume_key(Modifiers::ALT, *key))
        .map(|(_, to)| Action::Move { card, to })
    })
}

fn card_menu<C: Card>(
    response: &egui::Response,
    table: &Table<C>,
    card: &C,
    index: usize,
) -> Option<Action<C::Id>> {
    let id = card.id();
    let last = table.contents.cards.len() - 1;
    let editable = table.can_arrange();
    let mut action = None;
    response.context_menu(|ui| {
        ui.set_min_width(180.0);
        let mut item = |label: &str, enabled: bool, chosen: Action<C::Id>| {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                action = Some(chosen);
            }
        };
        item("Look inside", true, Action::Look { card: id, page: card.page().page });
        if card.is_whole_file() {
            item("Show in folder", true, Action::ShowInFolder(card.file().path.clone()));
            if table.contents.mode == Mode::PickAndArrange {
                item("Turn into pages", editable, Action::Spread(id));
            }
        } else if table.contents.mode.arranges() {
            item("Turn right", editable, Action::TurnRight(id));
            item("Turn left", editable, Action::TurnLeft(id));
        }
        if table.contents.mode.arranges() {
            item("Move to start", editable && index > 0, Action::Move { card: id, to: 0 });
            item("Move to end", editable && index < last, Action::Move { card: id, to: last });
            item("Remove", editable, Action::Remove(id));
        }
    });
    action
}

/// Buttons on top of a page. Everything they do can be done with the keyboard or the menu too.
fn corner_buttons<C: Card>(
    ui: &mut egui::Ui,
    card_rect: Rect,
    table: &Table<C>,
    card: &C,
) -> Option<Action<C::Id>> {
    let id = card.id();
    let name = card.name();
    let buttons = match table.contents.mode {
        Mode::Look => vec![],
        Mode::Pick => {
            vec![(icon::LOOK, format!("Look at {name}"), Action::Look { card: id, page: card.page().page })]
        }
        Mode::Arrange | Mode::PickAndArrange if card.is_whole_file() => {
            vec![(icon::CLOSE, card.remove_label(), Action::Remove(id))]
        }
        Mode::Arrange | Mode::PickAndArrange => {
            let mut buttons = vec![
                (icon::CLOSE, card.remove_label(), Action::Remove(id)),
                (icon::TURN, format!("Turn {name} right"), Action::TurnRight(id)),
            ];
            // A double-click is two picks here, so looking needs a button.
            if table.contents.mode == Mode::PickAndArrange && card_rect.width() >= THIRD_BUTTON_NEEDS {
                let look = Action::Look { card: id, page: card.page().page };
                buttons.push((icon::LOOK, format!("Look at {name}"), look));
            }
            buttons
        }
    };
    let mut chosen = None;
    for (place, (glyph, label, action)) in buttons.into_iter().enumerate() {
        let corner = card_rect.right_top() + vec2(-34.0 - 32.0 * place as f32, 6.0);
        let layout = egui::UiBuilder::new()
            .id_salt((id, place, "button"))
            .max_rect(Rect::from_min_size(corner, Vec2::splat(28.0)))
            .layout(egui::Layout::top_down(egui::Align::Center));
        let enabled = table.contents.editable || matches!(action, Action::Look { .. });
        let button = ui.scope_builder(layout, |ui| theme::floating_button(ui, glyph, &label, enabled));
        if button.inner.clicked() {
            chosen = Some(action);
        }
    }
    chosen
}

/// Paints the edges of the sheets under the first one. Returns where the first one goes.
fn paint_sheets_below(painter: &egui::Painter, tile: Rect) -> Rect {
    let most = SHEET_OFFSET * f32::from(SHEETS_BELOW);
    let first = Rect::from_min_max(tile.min + vec2(0.0, most), tile.max - vec2(most, 0.0));
    for sheet in (1..=SHEETS_BELOW).rev() {
        let offset = SHEET_OFFSET * f32::from(sheet);
        paint_tile(painter, first.translate(vec2(offset, -offset)), None, Stroke::new(1.0, COLORS.field));
    }
    first
}

/// Clicking a stack takes it apart, so only its mark picks it.
fn stack_tick<C: Card>(
    ui: &egui::Ui,
    tile: Rect,
    table: &Table<C>,
    card: &C,
    checked: bool,
) -> Option<Action<C::Id>> {
    let area = Rect::from_center_size(tick_center(tile), Vec2::splat(2.0 * TICK_RADIUS));
    let response = ui.interact(area, ui.scope_id().with((card.id(), "tick")), Sense::CLICK);
    let editable = table.contents.editable;
    let label = format!("Include {}", card.name());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, editable, checked, &label));
    let clicked = response.on_hover_text("Put it in the PDF or leave it out").clicked();
    (clicked && editable).then(|| Action::Select { card: card.id(), page: 0 })
}

fn tick_center(tile: Rect) -> Pos2 {
    tile.left_top() + vec2(20.0, 20.0)
}

/// The round mark that says whether a page is picked.
fn paint_check(ui: &egui::Ui, tile: Rect, checked: bool) {
    let center = tick_center(tile);
    let painter = ui.painter();
    if checked {
        painter.circle(center, TICK_RADIUS, COLORS.accent, Stroke::new(2.0, COLORS.on_accent));
        let font = theme::icons(12.0);
        painter.text(center, egui::Align2::CENTER_CENTER, icon::DONE, font, COLORS.on_accent);
    } else {
        painter.circle(center, 11.0, COLORS.surface, Stroke::new(1.5, COLORS.field));
    }
}

/// The gap that opens where the dragged card would land.
fn paint_open_place(ui: &egui::Ui, card: Rect) {
    let outline = Stroke::new(2.0, COLORS.accent);
    ui.painter().rect(page_tile(card), theme::RADIUS, COLORS.tint, outline, StrokeKind::Inside);
}

fn paint_document(
    painter: &egui::Painter,
    tile: Rect,
    previews: &mut Previews,
    file: &InputFile,
    PageChoice { page, turn }: PageChoice,
    outline: Stroke,
) {
    if let Some(Err(problem)) = previews.page_count(file) {
        paint_tile(painter, tile, None, outline);
        let (icon, message) = problem_text(problem);
        paint_problem(painter, tile, icon, message);
        return;
    }
    match previews.picture(file, page, Detail::Thumbnail) {
        Picture::Ready(texture) => paint_tile(painter, tile, Some((&texture, turn)), outline),
        Picture::Loading => paint_tile(painter, tile, None, outline),
        Picture::Failed => {
            paint_tile(painter, tile, None, outline);
            paint_problem(painter, tile, icon::WARNING, "No preview");
        }
    }
}

/// The name, and under it something more in smaller text.
fn paint_caption(ui: &egui::Ui, card: Rect, name: &str, note: &str, note_color: Color32) {
    let tile = page_tile(card);
    let corner = tile.left_bottom() + vec2(2.0, 8.0);
    let width = tile.width() - 4.0;
    let name = theme::one_line(ui, name, FontId::proportional(13.0), COLORS.ink, width);
    let below_name = name.size().y;
    ui.painter().galley(corner, name, COLORS.ink);
    let note = theme::one_line(ui, note, FontId::proportional(12.0), note_color, width);
    ui.painter().galley(corner + vec2(0.0, below_name + 2.0), note, note_color);
}
