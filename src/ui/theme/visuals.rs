//! egui `Style` construction for all ClickForge themes and the live theme switch.

use egui::{
    CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, ThemePreference, Visuals,
    vec2,
};

use crate::models::AppTheme;

use super::fonts::{font_family_bold, load_system_fonts};
use super::palette::{ThemePalette, palette_for, set_active_theme};
use super::{
    CORNER_RADIUS_MD_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_BUTTON_PX,
    FONT_SIZE_HEADING_PX, FONT_SIZE_MONOSPACE_PX, FONT_SIZE_SMALL_PX,
};

const ITEM_SPACING_X_PX: f32 = 8.0;
const ITEM_SPACING_Y_PX: f32 = 6.0;
const BUTTON_PADDING_X_PX: f32 = 10.0;
const BUTTON_PADDING_Y_PX: f32 = 5.0;
const WINDOW_MARGIN_PX: i8 = 12;
const MENU_MARGIN_PX: i8 = 8;
const INDENT_PX: f32 = 16.0;
const COMBO_WIDTH_PX: f32 = 148.0;
const INTERACT_WIDTH_PX: f32 = 36.0;
const INTERACT_HEIGHT_PX: f32 = 28.0;
const STROKE_WIDTH_PX: f32 = 1.0;
const TEXT_CURSOR_WIDTH_PX: f32 = 2.0;

/// Loads system fonts once, installs the startup dark style (`MochaDark` or `AutumnHearth`)
/// as egui's Dark style and `NatureLight` as egui's Light style, then activates `initial_theme`.
pub fn apply_clickforge_themes(egui_context: &egui::Context, initial_theme: AppTheme) {
    load_system_fonts(egui_context);
    let startup_dark_theme = if initial_theme.is_dark() {
        initial_theme
    } else {
        AppTheme::MochaDark
    };
    egui_context.set_style_of(
        egui::Theme::Dark,
        build_style(palette_for(startup_dark_theme)),
    );
    egui_context.set_style_of(
        egui::Theme::Light,
        build_style(palette_for(AppTheme::NatureLight)),
    );
    switch_egui_theme(egui_context, initial_theme);
}

/// Switches both the custom `palette()` tokens and egui's widget style to `next_theme`.
///
/// Call it before any panel paints in a frame so the frame uses exactly one palette.
pub fn switch_egui_theme(egui_context: &egui::Context, next_theme: AppTheme) {
    set_active_theme(next_theme);
    if next_theme.is_dark() {
        egui_context.set_style_of(egui::Theme::Dark, build_style(palette_for(next_theme)));
        egui_context.set_theme(ThemePreference::Dark);
    } else {
        egui_context.set_theme(ThemePreference::Light);
    }
}

/// Builds the complete egui `Style` (text styles, spacing, visuals) for one palette.
pub fn build_style(theme_palette: &ThemePalette) -> Style {
    let mut style = Style::default();
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(FONT_SIZE_SMALL_PX, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(FONT_SIZE_BODY_PX, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(FONT_SIZE_BUTTON_PX, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(FONT_SIZE_HEADING_PX, font_family_bold()),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(FONT_SIZE_MONOSPACE_PX, FontFamily::Monospace),
    );

    style.spacing.item_spacing = vec2(ITEM_SPACING_X_PX, ITEM_SPACING_Y_PX);
    style.spacing.button_padding = vec2(BUTTON_PADDING_X_PX, BUTTON_PADDING_Y_PX);
    style.spacing.window_margin = Margin::same(WINDOW_MARGIN_PX);
    style.spacing.menu_margin = Margin::same(MENU_MARGIN_PX);
    style.spacing.indent = INDENT_PX;
    style.spacing.combo_width = COMBO_WIDTH_PX;
    style.spacing.interact_size = vec2(INTERACT_WIDTH_PX, INTERACT_HEIGHT_PX);

    style.visuals = build_visuals(theme_palette);
    style
}

/// Builds egui `Visuals` for one palette, starting from egui's dark or light defaults.
pub fn build_visuals(theme_palette: &ThemePalette) -> Visuals {
    let mut visuals = if theme_palette.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = theme_palette.is_dark;
    visuals.panel_fill = theme_palette.surface_panel;
    visuals.window_fill = theme_palette.surface_panel;
    visuals.window_stroke = Stroke::new(STROKE_WIDTH_PX, theme_palette.border_strong);
    visuals.window_corner_radius = CornerRadius::same(CORNER_RADIUS_MD_PX);
    visuals.menu_corner_radius = CornerRadius::same(CORNER_RADIUS_MD_PX);
    visuals.window_shadow = theme_palette.window_shadow;
    visuals.popup_shadow = theme_palette.popup_shadow;
    visuals.extreme_bg_color = theme_palette.bg_canvas;
    visuals.text_edit_bg_color = Some(theme_palette.surface_code);
    visuals.faint_bg_color = theme_palette.surface_elevated;
    visuals.code_bg_color = theme_palette.surface_code;
    visuals.override_text_color = Some(theme_palette.text_primary);
    visuals.weak_text_color = Some(theme_palette.text_muted);
    visuals.hyperlink_color = theme_palette.accent_primary;
    visuals.warn_fg_color = theme_palette.status_warning;
    visuals.error_fg_color = theme_palette.status_danger_ink;
    visuals.selection.bg_fill = theme_palette.accent_tint;
    visuals.selection.stroke = Stroke::new(STROKE_WIDTH_PX, theme_palette.accent_primary);
    visuals.text_cursor.stroke = Stroke::new(TEXT_CURSOR_WIDTH_PX, theme_palette.accent_primary);

    apply_widget_visuals(&mut visuals, theme_palette);
    visuals
}

fn apply_widget_visuals(visuals: &mut Visuals, theme_palette: &ThemePalette) {
    let corner_small = CornerRadius::same(CORNER_RADIUS_SM_PX);
    let primary_ink = Stroke::new(STROKE_WIDTH_PX, theme_palette.text_primary);
    let widget_states = [
        (
            &mut visuals.widgets.noninteractive,
            theme_palette.surface_panel,
            theme_palette.border_subtle,
        ),
        (
            &mut visuals.widgets.inactive,
            theme_palette.surface_elevated,
            theme_palette.border_subtle,
        ),
        (
            &mut visuals.widgets.hovered,
            theme_palette.surface_hover,
            theme_palette.border_strong,
        ),
        (
            &mut visuals.widgets.active,
            theme_palette.accent_tint,
            theme_palette.accent_primary,
        ),
        (
            &mut visuals.widgets.open,
            theme_palette.surface_hover,
            theme_palette.accent_primary,
        ),
    ];
    for (widget_visuals, fill_color, border_color) in widget_states {
        widget_visuals.bg_fill = fill_color;
        widget_visuals.weak_bg_fill = fill_color;
        widget_visuals.bg_stroke = Stroke::new(STROKE_WIDTH_PX, border_color);
        widget_visuals.fg_stroke = primary_ink;
        widget_visuals.corner_radius = corner_small;
    }
    visuals.widgets.hovered.expansion = 0.0;
    visuals.widgets.active.expansion = 0.0;
}
