//! ClickForge 3-theme design system.
//!
//! Colors are runtime tokens read through `palette()`, which resolves to Roast Mocha
//! (`AppTheme::MochaDark`), Meadow Grove (`AppTheme::NatureLight`), or Autumn Hearth
//! (`AppTheme::AutumnHearth`). Sizes, radii, and font roles are theme-independent constants.

mod fonts;
mod key_mapping;
mod palette;
mod palette_hearth;
mod palette_meadow;
mod palette_mocha;
mod surfaces;
mod visuals;

#[cfg(test)]
mod contrast_tests;

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Sense, Stroke, StrokeKind,
    pos2, vec2,
};

use crate::models::{BlockCategory, CustomBlockColor, ScriptExecutionPhase};

pub use fonts::{font_family_bold, font_family_mono_bold, font_family_semibold};
pub use key_mapping::map_egui_key_to_sdk_key;
pub use palette::{
    BlockVisualColors, CategoryPalettes, ThemePalette, active_theme, palette, palette_for,
    set_active_theme, with_alpha,
};
pub use palette_hearth::AUTUMN_HEARTH_PALETTE;
pub use palette_meadow::NATURE_LIGHT_PALETTE;
pub use palette_mocha::MOCHA_DARK_PALETTE;
pub use surfaces::{
    CardTone, PULSE_PERIOD_MS, add_primary_button, add_primary_cta, breathing_pulse_factor,
    build_card_frame, build_modal_frame, build_themed_modal, current_breathing_pulse_factor,
    paint_card_top_highlight,
};
pub use visuals::{apply_clickforge_themes, build_style, build_visuals, switch_egui_theme};

const BADGE_PADDING_X_PX: f32 = 6.0;
const BADGE_PADDING_Y_PX: f32 = 2.0;
const STROKE_WIDTH_PX: f32 = 1.0;

/// Inner UI control corner radius in logical pixels (concentric inside 8 px outer cards).
pub const CORNER_RADIUS_SM_PX: u8 = 4;

/// Outer panel, card, popover, and modal corner radius in logical pixels.
pub const CORNER_RADIUS_MD_PX: u8 = 8;

/// Rounded pill corner radius for segmented tracks, chips, and inline block wells.
pub const CORNER_RADIUS_PILL_PX: u8 = 10;

/// Small caption and metadata font size in logical pixels.
pub const FONT_SIZE_SMALL_PX: f32 = 12.0;

/// Primary UI body font size in logical pixels.
pub const FONT_SIZE_BODY_PX: f32 = 14.0;

/// Tabular monospace font size for timings, PIDs, and Rust code in logical pixels.
pub const FONT_SIZE_MONOSPACE_PX: f32 = 13.0;

/// Code editor monospace font size in logical pixels.
pub const FONT_SIZE_CODE_PX: f32 = 13.0;

/// Interactive button label font size in logical pixels.
pub const FONT_SIZE_BUTTON_PX: f32 = 13.5;

/// Section heading font size in logical pixels.
pub const FONT_SIZE_HEADING_PX: f32 = 17.5;

/// Builds a `RichText` span rendered in the SemiBold proportional family.
pub fn rich_semibold(text: impl Into<String>, size_px: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size_px, font_family_semibold()))
        .color(color)
}

/// Builds a `RichText` span rendered in the Bold proportional family.
pub fn rich_bold(text: impl Into<String>, size_px: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size_px, font_family_bold()))
        .color(color)
}

/// Builds a `RichText` span rendered in the Regular tabular monospace family.
pub fn rich_mono(text: impl Into<String>, size_px: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size_px, FontFamily::Monospace))
        .color(color)
}

/// Builds a `RichText` span rendered in the Bold tabular monospace family.
pub fn rich_mono_bold(text: impl Into<String>, size_px: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size_px, font_family_mono_bold()))
        .color(color)
}

/// Returns the active theme's block colors for a visual block category.
pub fn block_visual_colors(category: BlockCategory) -> BlockVisualColors {
    palette().block(category)
}

/// Returns the active theme's block colors mapped to a user-selected `CustomBlockColor`.
pub fn custom_block_visual_colors(color: CustomBlockColor) -> BlockVisualColors {
    let mapped_category = match color {
        CustomBlockColor::Coral => BlockCategory::Custom,
        CustomBlockColor::Blue => BlockCategory::Action,
        CustomBlockColor::Teal => BlockCategory::Timing,
        CustomBlockColor::Gold => BlockCategory::Control,
        CustomBlockColor::Amber => BlockCategory::Trigger,
    };
    palette().block(mapped_category)
}

/// Returns the swatch accent color displayed for a `CustomBlockColor` selector pill.
pub fn custom_block_swatch_color(color: CustomBlockColor) -> Color32 {
    custom_block_visual_colors(color).border
}

/// Returns the active theme's accent (border) color for a visual block category.
pub fn category_color(category: BlockCategory) -> Color32 {
    palette().block(category).border
}

/// Returns the status dot and label color for a script execution phase.
pub fn phase_status_color(phase: ScriptExecutionPhase) -> Color32 {
    let theme_palette = palette();
    match phase {
        ScriptExecutionPhase::Disabled => theme_palette.text_muted,
        ScriptExecutionPhase::WaitingForFocus => theme_palette.blocks.variable.border,
        ScriptExecutionPhase::Armed => theme_palette.accent_primary,
        ScriptExecutionPhase::Running => theme_palette.status_running_ink,
        ScriptExecutionPhase::Compiling => theme_palette.status_info_ink,
        ScriptExecutionPhase::StoppedByKillSwitch | ScriptExecutionPhase::Error => {
            theme_palette.status_danger_ink
        }
    }
}

/// Builds a crisp flat panel frame with explicit background fill and inner padding.
pub fn build_panel_frame(fill_color: Color32, margin_x_px: i8, margin_y_px: i8) -> Frame {
    Frame::NONE
        .fill(fill_color)
        .inner_margin(Margin::symmetric(margin_x_px, margin_y_px))
}

/// Paints a small crisp circular status indicator dot.
pub fn paint_status_dot(ui: &mut egui::Ui, dot_color: Color32, radius_px: f32) -> egui::Response {
    let diameter_px = radius_px * 2.0;
    let (dot_rect, response) =
        ui.allocate_exact_size(vec2(diameter_px, diameter_px), Sense::hover());
    ui.painter()
        .circle_filled(dot_rect.center(), radius_px, dot_color);
    response
}

/// Renders a compact bordered pill badge with explicit background, border, and ink colors.
///
/// Measures the label galley upfront and allocates its exact size so badges wrap cleanly onto the
/// next row inside `Ui::horizontal_wrapped` instead of crushing near the right edge.
pub fn render_badge_pill(
    ui: &mut egui::Ui,
    label_text: &str,
    fill_color: Color32,
    text_color: Color32,
    border_color: Color32,
) {
    let label_font = FontId::new(FONT_SIZE_SMALL_PX, font_family_semibold());
    let label_galley = ui
        .painter()
        .layout_no_wrap(label_text.to_string(), label_font, text_color);
    let pill_size_px = vec2(
        label_galley.size().x + BADGE_PADDING_X_PX * 2.0,
        label_galley.size().y + BADGE_PADDING_Y_PX * 2.0,
    );
    let (pill_rect, _response) = ui.allocate_exact_size(pill_size_px, Sense::hover());
    let stroke = if border_color == Color32::TRANSPARENT {
        Stroke::NONE
    } else {
        Stroke::new(STROKE_WIDTH_PX, border_color)
    };
    let painter = ui.painter();
    painter.rect(
        pill_rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        fill_color,
        stroke,
        StrokeKind::Inside,
    );
    let text_pos = pos2(
        pill_rect.left() + BADGE_PADDING_X_PX,
        pill_rect.center().y - label_galley.size().y * 0.5,
    );
    painter.galley(text_pos, label_galley, text_color);
}

/// Builds a bordered or borderless `egui::Button` with explicit palette styling.
pub(crate) fn build_styled_button(
    label: RichText,
    fill_color: Color32,
    border_color: Color32,
    corner_radius_px: u8,
    min_size_px: egui::Vec2,
) -> egui::Button<'static> {
    let stroke = if border_color == Color32::TRANSPARENT {
        Stroke::NONE
    } else {
        Stroke::new(STROKE_WIDTH_PX, border_color)
    };
    egui::Button::new(label)
        .fill(fill_color)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(corner_radius_px))
        .min_size(min_size_px)
}

/// Truncates display text safely on Unicode character boundaries with an ellipsis.
pub fn truncate_display_text(raw_text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let char_count = raw_text.chars().count();
    if char_count <= max_chars {
        return raw_text.to_string();
    }
    let visible_chars = max_chars.saturating_sub(1);
    let mut truncated: String = raw_text.chars().take(visible_chars).collect();
    truncated.push('…');
    truncated
}
