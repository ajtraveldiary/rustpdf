//! The window: Home and the tools in a list on the left, the chosen one beside it.

use std::path::Path;

use eframe::egui::{self, Align2, Response, Sense, vec2};

use crate::NAME;
use crate::closing::Closing;
use crate::drop_hint;
use crate::home::Home;
use crate::recent::RecentFiles;
use crate::theme::{self, COLORS, icon};
use crate::tools::scan_to_pdf::ScanToPdfTool;
use crate::tools::{self, Tool};
use crate::update::Updates;

const SIDEBAR_WIDTH: f32 = 216.0;
/// Only icons are left of the sidebar when the window is narrow.
const NARROW_SIDEBAR_WIDTH: f32 = 68.0;
const NARROW_WINDOW: f32 = 1000.0;
const ITEM_HEIGHT: f32 = 44.0;
const ITEM_PADDING: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Home,
    /// The position of a tool in the list.
    Tool(usize),
}

pub struct ToolkitApp {
    tools: Vec<Box<dyn Tool>>,
    screen: Screen,
    home: Home,
    recent: RecentFiles,
    closing: Closing,
    /// None if Windows updates the app.
    updates: Option<Updates>,
}

impl ToolkitApp {
    pub fn new(ctx: &egui::Context, recent: RecentFiles) -> Self {
        Self::with_scan_tool(ctx, recent, ScanToPdfTool::default())
    }

    pub fn with_scan_tool(ctx: &egui::Context, recent: RecentFiles, scan: ScanToPdfTool) -> Self {
        theme::install(ctx);
        Self {
            tools: tools::all(scan),
            screen: Screen::Home,
            home: Home::default(),
            recent,
            closing: Closing::default(),
            updates: Updates::of_this_app(),
        }
    }

    /// The same app, updated from elsewhere or by Windows. For tests.
    pub fn with_updates(self, updates: impl Into<Option<Updates>>) -> Self {
        Self { updates: updates.into(), ..self }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, narrow: bool) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_space(12.0);
        if !narrow {
            ui.horizontal(|ui| {
                ui.add_space(ITEM_PADDING);
                ui.label(egui::RichText::new(NAME).size(22.0).color(COLORS.muted));
            });
            ui.add_space(12.0);
        }
        let home = (Screen::Home, icon::HOME, "Home");
        let tools = self.tools.iter().enumerate();
        let tools = tools.map(|(index, tool)| (Screen::Tool(index), tool.icon(), tool.name()));
        for (screen, icon, name) in std::iter::once(home).chain(tools) {
            if sidebar_item(ui, icon, name, screen == self.screen, narrow).clicked() {
                self.screen = screen;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| self.update_item(ui, narrow));
    }

    /// At the bottom of the sidebar: which version this is, and a button to get a newer one, unless
    /// Windows does that.
    fn update_item(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let version = match &self.updates {
            Some(updates) => format!("Version {}", updates.version()),
            None => format!("Version {}", env!("CARGO_PKG_VERSION")),
        };
        if !narrow {
            ui.horizontal(|ui| {
                ui.add_space(ITEM_PADDING);
                ui.label(egui::RichText::new(&version).size(12.0).color(COLORS.muted));
            });
        }
        let Some(updates) = &mut self.updates else { return };
        let item = sidebar_item(ui, icon::REFRESH, updates.button(), false, narrow);
        if item.on_hover_text(version).clicked() {
            updates.clicked(ui.ctx());
        }
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        if let Some(tool) = self.home.show(ui, &self.tools, &mut self.recent) {
            self.screen = Screen::Tool(tool);
        }
        let hovered = ui.input(|input| input.raw.hovered_files.iter().find_map(|file| file.path.clone()));
        if let Some(tool) = self.tools.get(self.tool_for(hovered.as_deref())) {
            drop_hint::paint(ui, |count| tool.drop_text(count));
        }
    }

    /// The tool that gets a file dropped on Home: the first that can open it, or else the first of all,
    /// which then says why it can't.
    fn tool_for(&self, path: Option<&Path>) -> usize {
        path.and_then(|path| self.tools.iter().position(|tool| tool.accepts(path))).unwrap_or(0)
    }
}

impl eframe::App for ToolkitApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        for tool in &mut self.tools {
            tool.update(&mut self.recent);
        }
        let dropped = ui.input(|input| input.raw.dropped_files.first().map(|file| file.path().to_path_buf()));
        if let Some(path) = dropped.filter(|_| self.screen == Screen::Home) {
            self.screen = Screen::Tool(self.tool_for(Some(&path)));
        }
        let unsaved = self.tools.iter().enumerate().find_map(|(index, tool)| Some((index, tool.unsaved()?)));
        let was_asking = self.closing.is_asking();
        if self.closing.asks(ui.ctx(), unsaved.map(|(_, reason)| reason))
            && let Some((tool, _)) = unsaved
        {
            // Behind the question is what it is about.
            self.screen = Screen::Tool(tool);
        }
        if let Some(updates) = &mut self.updates {
            if was_asking && !self.closing.is_asking() && !self.closing.is_decided() {
                updates.stay_open();
            }
            updates.show(ui.ctx(), self.tools.iter().any(|tool| tool.is_busy()));
        }
        let narrow = ui.available_width() < NARROW_WINDOW;
        egui::Panel::left("sidebar")
            .exact_size(if narrow { NARROW_SIDEBAR_WIDTH } else { SIDEBAR_WIDTH })
            .resizable(false)
            .frame(egui::Frame::new().fill(COLORS.surface).inner_margin(12.0))
            .show(ui, |ui| self.sidebar(ui, narrow));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(COLORS.surface)).show(
            ui,
            |ui| match self.screen {
                Screen::Home => self.home(ui),
                Screen::Tool(index) => {
                    if let Some(tool) = self.tools.get_mut(index) {
                        tool.ui(ui, frame);
                    }
                }
            },
        );
    }

    fn on_exit(&mut self) {
        if let Some(updates) = &self.updates {
            updates.on_exit();
        }
    }
}

fn sidebar_item(ui: &mut egui::Ui, icon: &str, name: &str, selected: bool, narrow: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ITEM_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let painter = ui.painter();
    let round = rect.height() / 2.0;
    if selected {
        painter.rect_filled(rect, round, COLORS.tint);
    } else if response.hovered() {
        painter.rect_filled(rect, round, COLORS.hover);
    }
    if response.has_focus() {
        painter.rect_stroke(rect, round, (2.0, COLORS.accent), egui::StrokeKind::Inside);
    }
    let color = if selected { COLORS.accent_hover } else { COLORS.ink };
    let icon_at = rect.left_center() + vec2(ITEM_PADDING + 8.0, 0.0);
    painter.text(icon_at, Align2::CENTER_CENTER, icon, theme::icons(16.0), color);
    if narrow {
        return response.on_hover_text(name);
    }
    let name_at = icon_at + vec2(24.0, 0.0);
    painter.text(name_at, Align2::LEFT_CENTER, name, theme::medium(14.0), color);
    response
}
