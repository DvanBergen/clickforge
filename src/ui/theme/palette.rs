//! Runtime theme palette: semantic color tokens and the lock-free active theme selector.

use std::sync::atomic::{AtomicU8, Ordering};

use egui::{Color32, Shadow};

use crate::models::{AppTheme, BlockCategory};

use super::palette_hearth::AUTUMN_HEARTH_PALETTE;
use super::palette_meadow::NATURE_LIGHT_PALETTE;
use super::palette_mocha::MOCHA_DARK_PALETTE;

const MOCHA_DARK_CODE: u8 = 0;
const NATURE_LIGHT_CODE: u8 = 1;
const AUTUMN_HEARTH_CODE: u8 = 2;

const RED_CHANNEL_SHIFT_BITS: u32 = 16;
const GREEN_CHANNEL_SHIFT_BITS: u32 = 8;
const CHANNEL_MASK: u32 = 0xFF;

/// The single intended global: which palette every render call reads this frame.
static ACTIVE_THEME_CODE: AtomicU8 = AtomicU8::new(MOCHA_DARK_CODE);

/// Complete color set for rendering one visual block category with high contrast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockVisualColors {
    pub fill: Color32,
    pub fill_hover: Color32,
    pub border: Color32,
    pub top_highlight: Color32,
    pub spine_fill: Color32,
    pub pill_well_bg: Color32,
    pub pill_well_border: Color32,
    pub badge_bg: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
}

/// Block category color sets for one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryPalettes {
    pub trigger: BlockVisualColors,
    pub control: BlockVisualColors,
    pub action: BlockVisualColors,
    pub timing: BlockVisualColors,
    pub variable: BlockVisualColors,
    pub custom: BlockVisualColors,
}

/// Every semantic color token the workbench paints with, for one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub is_dark: bool,
    // Surfaces and ink.
    pub bg_canvas: Color32,
    pub surface_panel: Color32,
    pub surface_elevated: Color32,
    pub surface_hover: Color32,
    pub surface_code: Color32,
    pub row_hover_fill: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent_primary: Color32,
    pub accent_primary_hover: Color32,
    pub accent_tint: Color32,
    pub accent_ink_on_solid: Color32,
    // Semantic status.
    pub status_running: Color32,
    pub status_running_ink: Color32,
    pub status_running_tint: Color32,
    pub status_warning: Color32,
    pub status_warning_tint: Color32,
    pub status_danger_solid: Color32,
    pub status_danger_border: Color32,
    pub status_danger_ink: Color32,
    pub status_danger_tint: Color32,
    pub status_danger_ink_on_solid: Color32,
    pub status_info_ink: Color32,
    pub status_idle: Color32,
    // Rust syntax highlighting.
    pub syntax_keyword: Color32,
    pub syntax_type: Color32,
    pub syntax_string: Color32,
    pub syntax_comment: Color32,
    pub syntax_number: Color32,
    pub syntax_macro: Color32,
    pub syntax_function: Color32,
    // Canvas, overlays, and depth.
    pub canvas_grid_dot: Color32,
    pub modal_backdrop: Color32,
    pub card_top_highlight: Color32,
    pub block_chip_idle_overlay: Color32,
    pub block_chip_hover_overlay: Color32,
    pub drop_pocket_ready_fill: Color32,
    pub drop_pocket_idle_fill: Color32,
    pub card_shadow: Shadow,
    pub window_shadow: Shadow,
    pub popup_shadow: Shadow,
    // Block categories.
    pub blocks: CategoryPalettes,
}

impl ThemePalette {
    /// Returns the block color set for a visual block category.
    pub fn block(&self, category: BlockCategory) -> BlockVisualColors {
        match category {
            BlockCategory::Trigger => self.blocks.trigger,
            BlockCategory::Control => self.blocks.control,
            BlockCategory::Action => self.blocks.action,
            BlockCategory::Timing => self.blocks.timing,
            BlockCategory::Variable => self.blocks.variable,
            BlockCategory::Custom => self.blocks.custom,
        }
    }
}

/// Returns the palette for the currently active theme.
pub fn palette() -> &'static ThemePalette {
    palette_for(active_theme())
}

/// Returns the palette belonging to an explicit theme, independent of the active selection.
pub fn palette_for(theme: AppTheme) -> &'static ThemePalette {
    match theme {
        AppTheme::MochaDark => &MOCHA_DARK_PALETTE,
        AppTheme::NatureLight => &NATURE_LIGHT_PALETTE,
        AppTheme::AutumnHearth => &AUTUMN_HEARTH_PALETTE,
    }
}

/// Returns the theme every `palette()` call currently resolves to.
pub fn active_theme() -> AppTheme {
    match ACTIVE_THEME_CODE.load(Ordering::Relaxed) {
        NATURE_LIGHT_CODE => AppTheme::NatureLight,
        AUTUMN_HEARTH_CODE => AppTheme::AutumnHearth,
        _ => AppTheme::MochaDark,
    }
}

/// Selects the palette every subsequent `palette()` call returns.
///
/// Call through `switch_egui_theme` from the UI so egui's own widget style switches in the same frame.
pub fn set_active_theme(theme: AppTheme) {
    let theme_code = match theme {
        AppTheme::MochaDark => MOCHA_DARK_CODE,
        AppTheme::NatureLight => NATURE_LIGHT_CODE,
        AppTheme::AutumnHearth => AUTUMN_HEARTH_CODE,
    };
    ACTIVE_THEME_CODE.store(theme_code, Ordering::Relaxed);
}

/// Returns `color` with its alpha replaced by `alpha`, keeping the RGB channels.
pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Builds an opaque color from a `0xRRGGBB` literal.
pub(super) const fn color_from_hex(hex_rgb: u32) -> Color32 {
    let [red, green, blue] = split_hex_channels(hex_rgb);
    Color32::from_rgb(red, green, blue)
}

/// Builds a translucent color from a `0xRRGGBB` literal and an unmultiplied alpha.
pub(super) const fn color_from_hex_alpha(hex_rgb: u32, alpha: u8) -> Color32 {
    let [red, green, blue] = split_hex_channels(hex_rgb);
    Color32::from_rgba_unmultiplied_const(red, green, blue, alpha)
}

/// Builds a downward drop shadow with no spread.
pub(super) const fn drop_shadow(offset_y_px: i8, blur_px: u8, color: Color32) -> Shadow {
    Shadow {
        offset: [0, offset_y_px],
        blur: blur_px,
        spread: 0,
        color,
    }
}

/// Builds a block color set from ten `0xRRGGBB` literals in `BlockVisualColors` field order.
pub(super) const fn block_colors_from_hex(hex_values: [u32; 10]) -> BlockVisualColors {
    BlockVisualColors {
        fill: color_from_hex(hex_values[0]),
        fill_hover: color_from_hex(hex_values[1]),
        border: color_from_hex(hex_values[2]),
        top_highlight: color_from_hex(hex_values[3]),
        spine_fill: color_from_hex(hex_values[4]),
        pill_well_bg: color_from_hex(hex_values[5]),
        pill_well_border: color_from_hex(hex_values[6]),
        badge_bg: color_from_hex(hex_values[7]),
        text_primary: color_from_hex(hex_values[8]),
        text_muted: color_from_hex(hex_values[9]),
    }
}

const fn split_hex_channels(hex_rgb: u32) -> [u8; 3] {
    [
        ((hex_rgb >> RED_CHANNEL_SHIFT_BITS) & CHANNEL_MASK) as u8,
        ((hex_rgb >> GREEN_CHANNEL_SHIFT_BITS) & CHANNEL_MASK) as u8,
        (hex_rgb & CHANNEL_MASK) as u8,
    ]
}
