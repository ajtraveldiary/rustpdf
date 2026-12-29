//! The window: a rail of tools on the left, the selected one beside it.

use eframe::egui::{self, Align2, CornerRadius, FontId, Rect, Sense, vec2};

use crate::theme;
use crate::tools::{self, Tool};

const RAIL_WIDTH: f32 = 92.0;
const RAIL_ITEM_HEIGHT: f32 = 64.0;

pub struct ToolkitApp {
    tools: Vec<Box<dyn Tool>>,
    selected: usize,
}

impl ToolkitApp {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        Self { tools: tools::all(), selected: 0 }
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        for (index, tool) in self.tools.iter().enumerate() {
            if rail_item(ui, tool.as_ref(), index == self.selected).clicked() {
                self.selected = index;
            }
        }
    }
}

impl eframe::App for ToolkitApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let surface = theme::palette(ui).surface;
        egui::Panel::left("tools")
            .exact_size(RAIL_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(surface).inner_margin(6.0))
            .show(ui, |ui| self.rail(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(surface)).show(ui, |ui| {
            if let Some(tool) = self.tools.get_mut(self.selected) {
                tool.ui(ui, frame);
            }
        });
    }
}

fn rail_item(ui: &mut egui::Ui, tool: &dyn Tool, selected: bool) -> egui::Response {
    let colors = theme::palette(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), RAIL_ITEM_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, tool.name()));
    let painter = ui.painter();
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), colors.hover);
    }
    if selected {
        let mark = Rect::from_center_size(rect.left_center() + vec2(1.5, 0.0), vec2(3.0, 20.0));
        painter.rect_filled(mark, 1.5, colors.accent);
    }
    let icon_color = if selected { colors.accent } else { colors.muted };
    let center = rect.center();
    painter.text(
        center - vec2(0.0, 11.0),
        Align2::CENTER_CENTER,
        tool.icon(),
        theme::icons(20.0),
        icon_color,
    );
    painter.text(
        center + vec2(0.0, 15.0),
        Align2::CENTER_CENTER,
        tool.name(),
        FontId::proportional(12.0),
        colors.ink,
    );
    response
}
