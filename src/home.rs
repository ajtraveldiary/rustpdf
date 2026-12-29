//! The first screen: every tool as a card, and the files made lately.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, vec2};

use crate::pdf::render::{is_pdf, is_picture};
use crate::recent::{RecentFile, RecentFiles};
use crate::theme::{self, COLORS, icon, tool_color};
use crate::tools::Tool;

const MARGIN: egui::Margin = egui::Margin::symmetric(40, 32);
const CARD_SIZE: egui::Vec2 = vec2(228.0, 148.0);
const CARD_GAP: f32 = 16.0;
const CARD_PADDING: f32 = 20.0;
const ROW_HEIGHT: f32 = 52.0;
const AGE_WIDTH: f32 = 120.0;
const SUMMARY_WIDTH: f32 = 160.0;

#[derive(Default)]
pub struct Home {
    /// Why the last file could not be opened.
    problem: Option<String>,
}

enum RowAction {
    Open(PathBuf),
    ShowInFolder(PathBuf),
    Forget(PathBuf),
}

impl Home {
    /// Returns the position of the tool that was chosen.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tools: &[Box<dyn Tool>],
        recent: &mut RecentFiles,
    ) -> Option<usize> {
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(MARGIN)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("What do you need to do?").size(28.0));
                        ui.add_space(20.0);
                        let chosen = tool_cards(ui, tools);
                        self.recent_files(ui, recent);
                        chosen
                    })
                    .inner
            })
            .inner
    }

    fn recent_files(&mut self, ui: &mut egui::Ui, recent: &mut RecentFiles) {
        for problem in [recent.problem(), self.problem.as_deref()].into_iter().flatten() {
            ui.add_space(16.0);
            ui.colored_label(COLORS.danger, problem);
        }
        if recent.files().is_empty() {
            return;
        }
        ui.add_space(24.0);
        let mut clear = false;
        ui.horizontal(|ui| {
            ui.set_height(theme::BUTTON_HEIGHT);
            ui.label(theme::strong("Made recently", 16.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clear = theme::text_button(ui, "Clear list", true)
                    .on_hover_text("The files themselves stay where they are")
                    .clicked();
            });
        });
        let action = recent.files().iter().fold(None, |action, file| recent_row(ui, file).or(action));
        if clear {
            recent.clear();
            self.problem = None;
        }
        match action {
            Some(RowAction::Open(path)) => self.problem = problem_with(&path, opener::open),
            Some(RowAction::ShowInFolder(path)) => self.problem = problem_with(&path, opener::reveal),
            Some(RowAction::Forget(path)) => recent.remove(&path),
            None => {}
        }
    }
}

fn problem_with(
    path: &Path,
    action: impl FnOnce(PathBuf) -> Result<(), opener::OpenError>,
) -> Option<String> {
    let name = name_of(path);
    if !path.exists() {
        return Some(format!("{name} is not there any more. It may have been moved, renamed or deleted."));
    }
    action(path.to_path_buf()).err().map(|error| format!("Windows could not open {name}: {error}"))
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn tool_cards(ui: &mut egui::Ui, tools: &[Box<dyn Tool>]) -> Option<usize> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
        let mut clicked = None;
        for (index, tool) in tools.iter().enumerate() {
            if tool_card(ui, tool.as_ref()).clicked() {
                clicked = Some(index);
            }
        }
        clicked
    })
    .inner
}

fn tool_card(ui: &mut egui::Ui, tool: &dyn Tool) -> Response {
    let (rect, response) = ui.allocate_exact_size(CARD_SIZE, Sense::click());
    let label = format!("{}: {}", tool.name(), tool.description());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let fill = if response.hovered() { COLORS.hover } else { COLORS.surface };
    let outline =
        if response.has_focus() { Stroke::new(2.0, COLORS.accent) } else { Stroke::new(1.0, COLORS.line) };
    let painter = ui.painter();
    painter.rect(rect, 12, fill, outline, StrokeKind::Inside);
    let inside = rect.shrink(CARD_PADDING);
    painter.text(inside.min, Align2::LEFT_TOP, tool.icon(), theme::icons(28.0), tool.color());
    let description = FontId::proportional(14.0);
    painter.text(inside.left_bottom(), Align2::LEFT_BOTTOM, tool.description(), description, COLORS.muted);
    let above = inside.left_bottom() - vec2(0.0, 22.0);
    painter.text(above, Align2::LEFT_BOTTOM, tool.name(), theme::medium(16.0), COLORS.ink);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn recent_row(ui: &mut egui::Ui, file: &RecentFile) -> Option<RowAction> {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let name = name_of(&file.path);
    let label = format!("Open {name}, {}, {}", file.summary, file.age());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    paint_row(ui, rect, file, &name, &response);
    let mut action = response.clicked().then(|| RowAction::Open(file.path.clone()));
    response.context_menu(|ui| {
        ui.set_min_width(180.0);
        if ui.button("Open").clicked() {
            action = Some(RowAction::Open(file.path.clone()));
        }
        if ui.button("Show in folder").clicked() {
            action = Some(RowAction::ShowInFolder(file.path.clone()));
        }
        if ui.button("Remove from this list").clicked() {
            action = Some(RowAction::Forget(file.path.clone()));
        }
    });
    response.on_hover_text(file.path.display().to_string());
    action
}

fn paint_row(ui: &egui::Ui, rect: Rect, file: &RecentFile, name: &str, response: &Response) {
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, theme::RADIUS, COLORS.hover);
    }
    painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, COLORS.line));
    let middle = rect.left_center();
    let (icon, color) = file_icon(&file.path);
    painter.text(middle + vec2(8.0, 0.0), Align2::LEFT_CENTER, icon, theme::icons(20.0), color);
    let small = FontId::proportional(13.0);
    let age_at = rect.right_center() - vec2(AGE_WIDTH, 0.0);
    painter.text(age_at, Align2::LEFT_CENTER, file.age(), small.clone(), COLORS.muted);
    // In a narrow window the name matters more than what it was made from.
    let wide = rect.width() > 3.0 * SUMMARY_WIDTH + AGE_WIDTH;
    let name_right = if wide { age_at.x - SUMMARY_WIDTH } else { age_at.x };
    if wide {
        let summary_at = age_at - vec2(SUMMARY_WIDTH, 0.0);
        painter.text(summary_at, Align2::LEFT_CENTER, &file.summary, small, COLORS.muted);
    }
    let name_left = rect.left() + 40.0;
    let name = theme::one_line(ui, name, theme::medium(14.0), COLORS.ink, name_right - name_left - 12.0);
    let corner = egui::pos2(name_left, rect.center().y - name.size().y / 2.0);
    painter.galley(corner, name, COLORS.ink);
}

/// Told by its name, because looking at the disk could make the window wait.
fn file_icon(path: &Path) -> (&'static str, Color32) {
    if is_pdf(path) {
        (icon::PDF, COLORS.danger)
    } else if is_picture(path) {
        (icon::PICTURES, tool_color::GREEN)
    } else {
        (icon::FOLDER, tool_color::YELLOW)
    }
}
