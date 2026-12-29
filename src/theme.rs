//! Colours, fonts and icons, shared by every tool.
//!
//! The look is a light table: documents bring the colour, everything around them stays quiet.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::epaint::text::{FontTweak, VariationCoords};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, Theme,
};

pub const RADIUS: u8 = 6;
pub const BUTTON_HEIGHT: f32 = 32.0;
const ICON_SIZE: f32 = 14.0;
const ICON_BUTTON_PADDING: f32 = 8.0;
const SEMIBOLD: &str = "semibold";
const ICONS: &str = "icons";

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
    pub const ALL: [&str; 15] = [
        LOOK, CLEAR, ADD, CLOSE, PREVIOUS, NEXT, BACK, LOCK, WARNING, DONE, UNDO, SORT, FOLDER, OPEN,
        DOCUMENTS,
    ];
}

pub struct Palette {
    /// The surface documents lie on.
    pub table: Color32,
    /// Bars and buttons around the table.
    pub surface: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub shadow: Color32,
}

const LIGHT: Palette = Palette {
    table: Color32::from_rgb(0xE4, 0xE9, 0xEC),
    surface: Color32::from_rgb(0xF8, 0xFA, 0xFB),
    hover: Color32::from_rgb(0xE9, 0xEE, 0xF0),
    line: Color32::from_rgb(0xCF, 0xD7, 0xDC),
    ink: Color32::from_rgb(0x15, 0x21, 0x2B),
    muted: Color32::from_rgb(0x52, 0x62, 0x6E),
    accent: Color32::from_rgb(0x0B, 0x6B, 0x66),
    on_accent: Color32::WHITE,
    warning: Color32::from_rgb(0x8A, 0x55, 0x00),
    danger: Color32::from_rgb(0xB4, 0x2B, 0x2B),
    shadow: Color32::from_rgba_premultiplied(4, 6, 8, 46),
};

const DARK: Palette = Palette {
    table: Color32::from_rgb(0x18, 0x1F, 0x24),
    surface: Color32::from_rgb(0x22, 0x2B, 0x31),
    hover: Color32::from_rgb(0x2E, 0x39, 0x40),
    line: Color32::from_rgb(0x38, 0x45, 0x4D),
    ink: Color32::from_rgb(0xE9, 0xEF, 0xF2),
    muted: Color32::from_rgb(0x9F, 0xAF, 0xB9),
    accent: Color32::from_rgb(0x5F, 0xC9, 0xBD),
    on_accent: Color32::from_rgb(0x07, 0x25, 0x22),
    warning: Color32::from_rgb(0xE9, 0xB4, 0x5C),
    danger: Color32::from_rgb(0xF0, 0x8C, 0x84),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 120),
};

/// The colours for the theme in use, which follows Windows.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    apply_palette(ctx, Theme::Light, &LIGHT);
    apply_palette(ctx, Theme::Dark, &DARK);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.interact_size.y = BUTTON_HEIGHT;
        style.interaction.selectable_labels = false;
        // A fade would tint the white pages that scroll under it.
        style.spacing.scroll.fade.strength = 0.0;
        for (kind, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 22.0),
        ] {
            style.text_styles.insert(kind, FontId::proportional(size));
        }
    });
}

fn apply_palette(ctx: &egui::Context, theme: Theme, colors: &Palette) {
    ctx.style_mut_of(theme, |style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = colors.surface;
        visuals.window_fill = colors.surface;
        visuals.extreme_bg_color = colors.table;
        visuals.faint_bg_color = colors.hover;
        visuals.weak_text_color = Some(colors.muted);
        visuals.warn_fg_color = colors.warning;
        visuals.error_fg_color = colors.danger;
        visuals.window_stroke = Stroke::new(1.0, colors.line);
        visuals.selection.bg_fill = colors.accent;
        visuals.selection.stroke = Stroke::new(1.0, colors.on_accent);
        let widgets = &mut visuals.widgets;
        for (state, fill, stroke) in [
            (&mut widgets.noninteractive, colors.surface, colors.line),
            (&mut widgets.inactive, colors.surface, colors.line),
            (&mut widgets.hovered, colors.hover, colors.muted),
            (&mut widgets.active, colors.line, colors.accent),
            (&mut widgets.open, colors.hover, colors.line),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.fg_stroke = Stroke::new(1.0, colors.ink);
            state.corner_radius = CornerRadius::same(RADIUS);
            state.expansion = 0.0;
        }
        // The rail and handle of a slider need to stand out from the bar they sit on.
        widgets.inactive.bg_fill = colors.line;
    });
}

/// Windows' own interface fonts, with egui's built-in ones as a fallback.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let text = windows_font(&["SegUIVar.ttf", "segoeui.ttf"]);
    let bold = windows_font(&["SegUIVar.ttf", "seguisb.ttf"]).map(|font| {
        font.tweak(FontTweak { coords: VariationCoords::new([(b"wght", 600.0)]), ..Default::default() })
    });
    let icons = windows_font(&["SegoeIcons.ttf", "segmdl2.ttf"]);
    for (family, font) in [
        (FontFamily::Proportional, text),
        (FontFamily::Name(SEMIBOLD.into()), bold),
        (FontFamily::Name(ICONS.into()), icons),
    ] {
        let mut names = fallback.clone();
        if let Some(font) = font {
            let name = format!("windows-{family}");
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

/// A button that is only an icon. `label` is its tooltip and its name for screen readers.
pub fn icon_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
    let padding = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = egui::Vec2::splat(ICON_BUTTON_PADDING);
    let text = egui::RichText::new(icon).font(icons(ICON_SIZE));
    let button = egui::Button::new(text).min_size(egui::Vec2::splat(BUTTON_HEIGHT));
    let response = ui.add_enabled(enabled, button).on_hover_text(label);
    ui.spacing_mut().button_padding = padding;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// A button with an icon before its text.
pub fn button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
    let content = (egui::RichText::new(icon).font(icons(ICON_SIZE)), egui::RichText::new(label));
    let response =
        ui.add_enabled(enabled, egui::Button::new(content).min_size(egui::vec2(0.0, BUTTON_HEIGHT)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// The one button on a screen that moves the work forward.
pub fn primary_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
    let colors = palette(ui);
    let content = (
        egui::RichText::new(icon).font(icons(ICON_SIZE)).color(colors.on_accent),
        egui::RichText::new(label).font(semibold(14.0)).color(colors.on_accent),
    );
    let button = egui::Button::new(content)
        .fill(colors.accent)
        .stroke(Stroke::new(1.0, colors.accent))
        .min_size(egui::vec2(0.0, 36.0));
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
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
}
