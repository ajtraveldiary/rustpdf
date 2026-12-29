//! The window: a list of tools on the left, the selected one on the right.

use eframe::egui;

use crate::tools::{self, Tool};

const TOOL_LIST_WIDTH: f32 = 170.0;

pub struct ToolkitApp {
    tools: Vec<Box<dyn Tool>>,
    selected: usize,
}

impl Default for ToolkitApp {
    fn default() -> Self {
        Self { tools: tools::all(), selected: 0 }
    }
}

impl eframe::App for ToolkitApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::left("tools").exact_size(TOOL_LIST_WIDTH).show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading("Toolkit");
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                for (index, tool) in self.tools.iter().enumerate() {
                    ui.selectable_value(&mut self.selected, index, tool.name());
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(tool) = self.tools.get_mut(self.selected) {
                tool.ui(ui, frame);
            }
        });
    }
}
