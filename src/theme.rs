//! Colours, fonts, icons and buttons, shared by every tool.
//!
//! The look follows Google Workspace: white, grey lines, and one blue for whatever matters most.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::style::WidgetVisuals;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Galley, IntoAtoms, Response,
    RichText, Sense, Stroke, Theme, Vec2, pos2, vec2,
};

pub const RADIUS: u8 = 8;
pub const BUTTON_HEIGHT: f32 = 40.0;
const ICON_BUTTON_SIZE: f32 = 36.0;
const SMALL_BUTTON_SIZE: f32 = 28.0;
const ICON_SIZE: f32 = 14.0;
const FIELD_RADIUS: u8 = 4;
pub const FIELD_HEIGHT: f32 = 44.0;
const MEDIUM: &str = "medium";
const ICONS: &str = "icons";

const GOOGLE_SANS: &[u8] = include_bytes!("../assets/fonts/GoogleSans-Regular.ttf");
const GOOGLE_SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/GoogleSans-Medium.ttf");

/// Glyphs from the icon font that comes with Windows.
pub mod icon {
    pub const ADD: &str = "\u{E710}";
    pub const CLOSE: &str = "\u{E711}";
    pub const PREVIOUS: &str = "\u{E76B}";
    pub const NEXT: &str = "\u{E76C}";
    pub const BACK: &str = "\u{E72B}";
    pub const LOCK: &str = "\u{E72E}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const DONE: &str = "\u{E73E}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const SORT: &str = "\u{E8CB}";
    pub const FOLDER: &str = "\u{E838}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const DOCUMENTS: &str = "\u{E8C8}";
    pub const LOOK: &str = "\u{E890}";
    pub const CLEAR: &str = "\u{E74D}";
    pub const HOME: &str = "\u{E80F}";
    pub const PDF: &str = "\u{EA90}";
    pub const ALL: [&str; 17] = [
        HOME, PDF, LOOK, CLEAR, ADD, CLOSE, PREVIOUS, NEXT, BACK, LOCK, WARNING, DONE, UNDO, SORT, FOLDER,
        OPEN, DOCUMENTS,
    ];
}

pub struct Palette {
    pub surface: Color32,
    pub hover: Color32,
    pub line: Color32,
    /// The outline of a text field, which has to stand out more than other lines.
    pub field: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    /// Behind whatever is selected.
    pub tint: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub shadow: Color32,
}

pub const COLORS: Palette = Palette {
    surface: Color32::WHITE,
    hover: Color32::from_rgb(0xF1, 0xF3, 0xF4),
    line: Color32::from_rgb(0xDA, 0xDC, 0xE0),
    field: Color32::from_rgb(0x80, 0x86, 0x8B),
    ink: Color32::from_rgb(0x20, 0x21, 0x24),
    muted: Color32::from_rgb(0x5F, 0x63, 0x68),
    accent: Color32::from_rgb(0x1A, 0x73, 0xE8),
    accent_hover: Color32::from_rgb(0x17, 0x65, 0xCC),
    accent_pressed: Color32::from_rgb(0x17, 0x4E, 0xA6),
    tint: Color32::from_rgb(0xE8, 0xF0, 0xFE),
    on_accent: Color32::WHITE,
    success: Color32::from_rgb(0x18, 0x80, 0x38),
    warning: Color32::from_rgb(0xB0, 0x60, 0x00),
    danger: Color32::from_rgb(0xD9, 0x30, 0x25),
    shadow: Color32::from_rgba_premultiplied(15, 16, 17, 64),
};

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

/// Sets the look of the window. It is white even when Windows is dark.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Light);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 7.0);
        style.spacing.interact_size.y = 32.0;
        style.interaction.selectable_labels = false;
        // A fade would tint the white pages that scroll under it.
        style.spacing.scroll.fade.strength = 0.0;
        for (kind, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 24.0),
        ] {
            style.text_styles.insert(kind, FontId::proportional(size));
        }
        style.visuals = visuals(&COLORS);
    });
}

fn visuals(colors: &Palette) -> egui::Visuals {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = colors.surface;
    visuals.window_fill = colors.surface;
    visuals.extreme_bg_color = colors.surface;
    visuals.faint_bg_color = colors.hover;
    visuals.weak_text_color = Some(colors.muted);
    visuals.warn_fg_color = colors.warning;
    visuals.error_fg_color = colors.danger;
    visuals.window_stroke = Stroke::new(1.0, colors.line);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    visuals.selection.bg_fill = colors.accent.gamma_multiply(0.25);
    visuals.selection.stroke = Stroke::new(2.0, colors.accent);
    let widgets = &mut visuals.widgets;
    for (state, fill, stroke) in [
        (&mut widgets.noninteractive, colors.surface, colors.line),
        (&mut widgets.inactive, colors.surface, colors.line),
        (&mut widgets.hovered, colors.hover, colors.line),
        (&mut widgets.active, colors.hover, colors.accent),
        (&mut widgets.open, colors.hover, colors.line),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, colors.ink);
        state.corner_radius = CornerRadius::same(FIELD_RADIUS);
        state.expansion = 0.0;
    }
    visuals
}

/// Google Sans for text. Windows' fonts draw the icons and any letter Google Sans lacks.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(font) = windows_font(&["SegUIVar.ttf", "segoeui.ttf"]) {
        fonts.font_data.insert("windows".into(), Arc::new(font));
        fallback.insert(0, "windows".into());
    }
    for (family, font) in [
        (FontFamily::Proportional, Some(FontData::from_static(GOOGLE_SANS))),
        (FontFamily::Name(MEDIUM.into()), Some(FontData::from_static(GOOGLE_SANS_MEDIUM))),
        (FontFamily::Name(ICONS.into()), windows_font(&["SegoeIcons.ttf", "segmdl2.ttf"])),
    ] {
        let mut names = fallback.clone();
        if let Some(font) = font {
            let name = format!("toolkit-{family}");
            fonts.font_data.insert(name.clone(), Arc::new(font));
            names.insert(0, name);
        }
        fonts.families.insert(family, names);
    }
    fonts
}

/// The first of `names` that this version of Windows has.
fn windows_font(names: &[&str]) -> Option<FontData> {
    let folder = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
    names.iter().find_map(|name| fs::read(folder.join(name)).ok()).map(FontData::from_owned)
}

/// Text in the slightly heavier weight, for names and buttons.
pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(medium(size))
}

/// Lays out text on one line of at most `width`, ending in "…" if it does not fit.
pub fn one_line(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

const CLICK_OR_KEYS: Sense = Sense::CLICK.union(Sense::FOCUSABLE);

/// How a rounded button behaves, and its colours at rest, under the pointer, and pressed or focused.
struct Look {
    fills: [Color32; 3],
    outline: Color32,
    focus: Color32,
    sense: Sense,
}

const FILLED: Look = Look {
    fills: [COLORS.accent, COLORS.accent_hover, COLORS.accent_pressed],
    outline: Color32::TRANSPARENT,
    focus: COLORS.ink,
    sense: CLICK_OR_KEYS,
};
const OUTLINED: Look = Look {
    fills: [COLORS.surface, COLORS.hover, COLORS.tint],
    outline: COLORS.line,
    focus: COLORS.accent,
    sense: CLICK_OR_KEYS,
};
const BARE: Look = Look {
    fills: [Color32::TRANSPARENT, COLORS.hover, COLORS.tint],
    outline: Color32::TRANSPARENT,
    focus: COLORS.accent,
    sense: CLICK_OR_KEYS,
};
/// Tab and the arrow keys pass over it.
const FLOATING: Look = Look { sense: Sense::CLICK, ..OUTLINED };

/// The one button on a screen that moves the work forward. A `width` of zero fits the text.
pub fn primary_button(ui: &mut egui::Ui, label: &str, width: f32, enabled: bool) -> Response {
    let text = strong(label, 14.0).color(COLORS.on_accent);
    let size = vec2(width, FIELD_HEIGHT);
    if width == 0.0 {
        return rounded(ui, text, label, &FILLED, size, 20.0, enabled);
    }
    // The text of a button wider than it follows the layout around it.
    let centered = egui::Layout::top_down(egui::Align::Center);
    ui.allocate_ui_with_layout(size, centered, |ui| rounded(ui, text, label, &FILLED, size, 20.0, enabled))
        .inner
}

/// A button for everything else. `icon` goes before the text; it can be empty.
pub fn button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> Response {
    let text = strong(label, 14.0).color(COLORS.accent);
    let size = vec2(0.0, BUTTON_HEIGHT);
    if icon.is_empty() {
        return rounded(ui, text, label, &OUTLINED, size, 16.0, enabled);
    }
    let icon = RichText::new(icon).font(icons(ICON_SIZE)).color(COLORS.accent);
    rounded(ui, (icon, text), label, &OUTLINED, size, 18.0, enabled)
}

/// A button that is only blue text.
pub fn text_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> Response {
    let text = strong(label, 14.0).color(COLORS.accent);
    rounded(ui, text, label, &BARE, vec2(0.0, ICON_BUTTON_SIZE), 12.0, enabled)
}

/// A button that is only an icon. `label` is its tooltip and its name for screen readers.
pub fn icon_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> Response {
    let text = RichText::new(icon).font(icons(ICON_SIZE)).color(COLORS.muted);
    rounded(ui, text, label, &BARE, Vec2::splat(ICON_BUTTON_SIZE), 0.0, enabled).on_hover_text(label)
}

/// A small icon button that stays readable on top of a page. It is for the mouse only, so what it does
/// needs a key as well.
pub fn floating_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> Response {
    let text = RichText::new(icon).font(icons(11.0)).color(COLORS.ink);
    rounded(ui, text, label, &FLOATING, Vec2::splat(SMALL_BUTTON_SIZE), 0.0, enabled).on_hover_text(label)
}

fn rounded<'a>(
    ui: &mut egui::Ui,
    content: impl IntoAtoms<'a>,
    label: &str,
    look: &Look,
    size: Vec2,
    padding: f32,
    enabled: bool,
) -> Response {
    let button = egui::Button::new(content).min_size(size).sense(look.sense);
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = vec2(padding, 0.0);
            // Otherwise a small button is stretched to the usual height.
            ui.spacing_mut().interact_size.y = size.y;
            let widgets = &mut ui.visuals_mut().widgets;
            let states: [(&mut WidgetVisuals, Color32); 3] = [
                (&mut widgets.inactive, look.outline),
                (&mut widgets.hovered, look.outline),
                (&mut widgets.active, look.focus),
            ];
            for ((state, outline), fill) in states.into_iter().zip(look.fills) {
                state.weak_bg_fill = fill;
                state.bg_stroke = Stroke::new(1.0, outline);
                state.corner_radius = CornerRadius::same((size.y / 2.0) as u8);
            }
            ui.add_enabled(enabled, button)
        })
        .inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// A slider with a round blue handle.
pub fn slider(ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>) -> Response {
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            let visuals = ui.visuals_mut();
            visuals.selection.bg_fill = COLORS.accent;
            // The slider can only paint its handle in the colour of the rail, so it is painted over below.
            for state in
                [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active]
            {
                state.bg_fill = COLORS.line;
                state.fg_stroke = Stroke::NONE;
            }
            let slider = egui::Slider::new(value, range.clone()).show_value(false).trailing_fill(true);
            ui.add(slider.handle_shape(egui::style::HandleShape::Circle))
        })
        .inner;
    let rect = response.rect;
    let travel = rect.x_range().shrink(rect.height() / 2.5);
    let center = pos2(egui::remap_clamp(*value, range, travel.min..=travel.max), rect.center().y);
    let radius = if response.hovered() || response.has_focus() { 10.0 } else { 9.0 };
    ui.painter().circle_filled(center, radius, COLORS.accent);
    response
}

/// A one-line text field with a fixed `ending` that is not part of the text.
pub fn text_field(ui: &mut egui::Ui, text: &mut String, ending: &str, enabled: bool) -> Response {
    let id = ui.next_auto_id();
    let focused = ui.memory(|memory| memory.has_focus(id));
    let outline = if focused { Stroke::new(2.0, COLORS.accent) } else { Stroke::new(1.0, COLORS.field) };
    let frame = egui::Frame::new()
        .fill(COLORS.surface)
        .stroke(outline)
        .corner_radius(FIELD_RADIUS)
        .inner_margin(egui::Margin::symmetric(12, 0));
    let field = egui::TextEdit::singleline(text)
        .id(id)
        .suffix(RichText::new(ending).color(COLORS.muted))
        .font(FontId::proportional(15.0))
        .frame(frame)
        .align(egui::Align2::LEFT_CENTER)
        .min_size(vec2(0.0, FIELD_HEIGHT - 4.0))
        .desired_width(f32::INFINITY);
    ui.add_enabled(enabled, field)
}

#[cfg(test)]
mod tests {
    use eframe::egui::epaint::TextOptions;
    use eframe::egui::epaint::text::Fonts;

    use super::*;

    #[test]
    fn every_icon_can_be_drawn() {
        let mut fonts = Fonts::new(TextOptions::default(), fonts());

        for icon in icon::ALL {
            assert!(
                fonts.has_glyphs(&icons(14.0), icon),
                "U+{:X} is missing",
                icon.chars().next().unwrap() as u32
            );
        }
    }

    #[test]
    fn text_uses_google_sans() {
        let fonts = fonts();

        for (family, file) in
            [(FontFamily::Proportional, GOOGLE_SANS), (FontFamily::Name(MEDIUM.into()), GOOGLE_SANS_MEDIUM)]
        {
            let first = &fonts.families[&family][0];
            assert!(fonts.font_data[first].font.as_ref().as_ref() == file, "{family} starts with {first}");
        }
    }
}
