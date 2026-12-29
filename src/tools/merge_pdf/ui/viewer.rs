//! Looking inside one PDF: its pages in a strip, the chosen one large.

use eframe::egui::{
    self, Event, FontId, Key, Modifiers, MouseWheelUnit, Rect, Sense, Stroke, StrokeKind, Vec2, vec2,
};

use super::paper::{paint_centered, paint_problem};
use crate::theme::{self, icon};
use crate::tools::merge_pdf::files::{FileId, PdfFile};
use crate::tools::merge_pdf::previews::{Detail, Picture, Previews};

const STRIP_WIDTH: f32 = 148.0;
const STRIP_ITEM: Vec2 = vec2(116.0, 150.0);
const STRIP_GAP: f32 = 8.0;
const PAGE_MARGIN: f32 = 24.0;

pub struct Viewer {
    pub file: FileId,
    page: usize,
    /// Scrolling that has not added up to a whole page yet.
    wheel: f32,
    /// Set when the strip should scroll to the page that was just chosen.
    reveal: bool,
}

impl Viewer {
    pub fn new(file: FileId) -> Self {
        Self { file, page: 0, wheel: 0.0, reveal: false }
    }

    /// Returns `false` once the user is done looking.
    pub fn show(&mut self, ui: &mut egui::Ui, file: &PdfFile, previews: &mut Previews) -> bool {
        let count = previews.page_count(file).and_then(Result::ok).unwrap_or(1);
        let colors = theme::palette(ui);
        self.keys(ui, count);
        let mut open = !ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        egui::Panel::top("viewer_bar")
            .frame(egui::Frame::new().fill(colors.surface).inner_margin(egui::Margin::symmetric(16, 10)))
            .show(ui, |ui| open &= !self.bar(ui, file, count));
        if count > 1 {
            egui::Panel::left("viewer_strip")
                .exact_size(STRIP_WIDTH)
                .resizable(false)
                .frame(egui::Frame::new().fill(colors.surface))
                .show(ui, |ui| self.strip(ui, file, previews, count));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(colors.table).inner_margin(PAGE_MARGIN))
            .show(ui, |ui| self.large_page(ui, file, previews, count));
        open
    }

    fn go_to(&mut self, page: usize, count: usize) {
        let page = page.min(count - 1);
        self.reveal |= page != self.page;
        self.page = page;
    }

    fn keys(&mut self, ui: &egui::Ui, count: usize) {
        let page = self.page;
        let target = ui.input_mut(|input| {
            [
                (Key::ArrowLeft, page.saturating_sub(1)),
                (Key::ArrowUp, page.saturating_sub(1)),
                (Key::PageUp, page.saturating_sub(1)),
                (Key::ArrowRight, page + 1),
                (Key::ArrowDown, page + 1),
                (Key::PageDown, page + 1),
                (Key::Home, 0),
                (Key::End, count - 1),
            ]
            .into_iter()
            .find(|(key, _)| input.consume_key(Modifiers::NONE, *key))
        });
        if let Some((_, target)) = target {
            self.go_to(target, count);
        }
    }

    /// Returns `true` when Back was clicked.
    fn bar(&mut self, ui: &mut egui::Ui, file: &PdfFile, count: usize) -> bool {
        ui.horizontal(|ui| {
            let back = theme::button(ui, icon::BACK, "Back", true).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, icon::NEXT, "Next page", self.page + 1 < count).clicked() {
                    self.go_to(self.page + 1, count);
                }
                if theme::icon_button(ui, icon::PREVIOUS, "Previous page", self.page > 0).clicked() {
                    self.go_to(self.page - 1, count);
                }
                ui.label(format!("Page {} of {count}", self.page + 1));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    let name = egui::RichText::new(file.name()).font(theme::semibold(16.0));
                    ui.add(egui::Label::new(name).truncate()).on_hover_text(file.path.display().to_string());
                });
            });
            back
        })
        .inner
    }

    fn strip(&mut self, ui: &mut egui::Ui, file: &PdfFile, previews: &mut Previews, count: usize) {
        egui::ScrollArea::vertical().id_salt(file.id).auto_shrink(false).show(ui, |ui| {
            let step = STRIP_ITEM.y + STRIP_GAP;
            let size = vec2(ui.available_width(), count as f32 * step + STRIP_GAP);
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            let corner = area.min + vec2((area.width() - STRIP_ITEM.x) / 2.0, STRIP_GAP);
            if std::mem::take(&mut self.reveal) {
                let chosen = corner + vec2(0.0, self.page as f32 * step);
                ui.scroll_to_rect(Rect::from_min_size(chosen, STRIP_ITEM).expand(STRIP_GAP), None);
            }
            for page in 0..count {
                let rect = Rect::from_min_size(corner + vec2(0.0, page as f32 * step), STRIP_ITEM);
                if ui.is_rect_visible(rect) && strip_page(ui, rect, file, previews, page, page == self.page) {
                    self.page = page;
                }
            }
        });
    }

    fn large_page(&mut self, ui: &mut egui::Ui, file: &PdfFile, previews: &mut Previews, count: usize) {
        let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        if response.contains_pointer() {
            self.turn_with_wheel(ui, count);
        }
        if self.page + 1 < count {
            previews.picture(file, self.page + 1, Detail::Large);
        }
        let colors = theme::palette(ui);
        match previews.picture(file, self.page, Detail::Large) {
            Picture::Ready(texture) => {
                paint_centered(ui.painter(), area, Some(&texture), colors);
            }
            Picture::Loading => {
                // The small picture is usually there already, so the page never flashes white.
                let small = match previews.picture(file, self.page, Detail::Thumbnail) {
                    Picture::Ready(texture) => Some(texture),
                    Picture::Loading | Picture::Failed => None,
                };
                paint_centered(ui.painter(), area, small.as_ref(), colors);
            }
            Picture::Failed => {
                let sheet = paint_centered(ui.painter(), area, None, colors);
                paint_problem(ui.painter(), sheet, icon::WARNING, "This page can't be shown");
            }
        }
    }

    fn turn_with_wheel(&mut self, ui: &egui::Ui, count: usize) {
        let notches: f32 = ui.input(|input| {
            let notches = input.raw.events.iter().map(|event| match event {
                Event::MouseWheel { unit: MouseWheelUnit::Line | MouseWheelUnit::Page, delta, .. } => delta.y,
                _ => 0.0,
            });
            notches.sum()
        });
        self.wheel -= notches;
        if self.wheel >= 1.0 {
            self.go_to(self.page + 1, count);
            self.wheel = 0.0;
        } else if self.wheel <= -1.0 {
            self.go_to(self.page.saturating_sub(1), count);
            self.wheel = 0.0;
        }
    }
}

/// One page in the strip. Returns `true` when it was clicked.
fn strip_page(
    ui: &egui::Ui,
    rect: Rect,
    file: &PdfFile,
    previews: &mut Previews,
    page: usize,
    chosen: bool,
) -> bool {
    let colors = theme::palette(ui);
    let response = ui.interact(rect, ui.scope_id().with(page), Sense::click());
    response.widget_info(|| {
        let label = format!("Go to page {}", page + 1);
        egui::WidgetInfo::selected(egui::Role::Button, true, chosen, label)
    });
    if chosen || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, theme::RADIUS, colors.hover);
    }
    if chosen {
        ui.painter().rect_stroke(rect, theme::RADIUS, Stroke::new(2.0, colors.accent), StrokeKind::Inside);
    }
    let picture = match previews.picture(file, page, Detail::Thumbnail) {
        Picture::Ready(texture) => Some(texture),
        Picture::Loading | Picture::Failed => None,
    };
    let page_area = Rect::from_min_max(rect.min + vec2(8.0, 8.0), rect.max - vec2(8.0, 24.0));
    paint_centered(ui.painter(), page_area, picture.as_ref(), colors);
    let number_at = rect.center_bottom() - vec2(0.0, 11.0);
    let color = if chosen { colors.accent } else { colors.muted };
    ui.painter().text(number_at, egui::Align2::CENTER_CENTER, page + 1, FontId::proportional(12.0), color);
    response.clicked()
}
