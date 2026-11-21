//! Meadow Grove (`AppTheme::NatureLight`): crisp botanical daylight palette.
//!
//! Shadows are olive-tinted instead of pure black so light cards never look dirty-gray.

use super::palette::{
    CategoryPalettes, ThemePalette, block_colors_from_hex, color_from_hex, color_from_hex_alpha,
    drop_shadow,
};

/// Olive shadow base shared by every Meadow Grove drop shadow.
const OLIVE_SHADOW_HEX: u32 = 0x2A3D22;

/// Botanical green daylight theme palette.
pub const NATURE_LIGHT_PALETTE: ThemePalette = ThemePalette {
    is_dark: false,
    bg_canvas: color_from_hex(0xEDF2E8),
    surface_panel: color_from_hex(0xF6F9F2),
    surface_elevated: color_from_hex(0xFCFEF9),
    surface_hover: color_from_hex(0xE2EBDB),
    surface_code: color_from_hex(0xF7F8EE),
    row_hover_fill: color_from_hex(0xE8F0E2),
    border_subtle: color_from_hex(0xD2DEC9),
    border_strong: color_from_hex(0x80967A),
    text_primary: color_from_hex(0x17291D),
    text_muted: color_from_hex(0x4A5F50),
    accent_primary: color_from_hex(0x13704F),
    accent_primary_hover: color_from_hex(0x0E5C40),
    accent_tint: color_from_hex(0xDAEEE2),
    accent_ink_on_solid: color_from_hex(0xFFFFFF),
    status_running: color_from_hex(0x2F8A3A),
    status_running_ink: color_from_hex(0x1F6B29),
    status_running_tint: color_from_hex(0xE0F1DA),
    status_warning: color_from_hex(0x965606),
    status_warning_tint: color_from_hex(0xFAEBD2),
    status_danger_solid: color_from_hex(0xB02A22),
    status_danger_border: color_from_hex(0xC2453C),
    status_danger_ink: color_from_hex(0xA3261F),
    status_danger_tint: color_from_hex(0xFBE5E1),
    status_danger_ink_on_solid: color_from_hex(0xFFFFFF),
    status_info_ink: color_from_hex(0x1F607A),
    status_idle: color_from_hex(0x7E907F),
    syntax_keyword: color_from_hex(0x94400E),
    syntax_type: color_from_hex(0x12666A),
    syntax_string: color_from_hex(0x3A761B),
    syntax_comment: color_from_hex(0x5F6F63),
    syntax_number: color_from_hex(0xA02F5E),
    syntax_macro: color_from_hex(0x6E4A8E),
    syntax_function: color_from_hex(0x7A5600),
    canvas_grid_dot: color_from_hex(0xC9D6C0),
    modal_backdrop: color_from_hex_alpha(0x1C2C1E, 84),
    card_top_highlight: color_from_hex_alpha(0xFFFFFF, 210),
    block_chip_idle_overlay: color_from_hex_alpha(0x17291D, 22),
    block_chip_hover_overlay: color_from_hex_alpha(0xFFFFFF, 170),
    drop_pocket_ready_fill: color_from_hex_alpha(0xDAEEE2, 200),
    drop_pocket_idle_fill: color_from_hex_alpha(0xF6F9F2, 170),
    card_shadow: drop_shadow(3, 12, color_from_hex_alpha(OLIVE_SHADOW_HEX, 30)),
    window_shadow: drop_shadow(8, 26, color_from_hex_alpha(OLIVE_SHADOW_HEX, 46)),
    popup_shadow: drop_shadow(6, 18, color_from_hex_alpha(OLIVE_SHADOW_HEX, 40)),
    blocks: CategoryPalettes {
        // Apricot.
        trigger: block_colors_from_hex([
            0xFBE7D5, 0xF7DAC0, 0xB85E1C, 0xFFF5EC, 0xF2D3B6, 0xFFFBF7, 0xDDA87E, 0xF2CBA8,
            0x3A1B06, 0x7A3F14,
        ]),
        // Buttercup.
        control: block_colors_from_hex([
            0xF7EDC8, 0xF1E2AE, 0xA07A12, 0xFFFAE8, 0xEEDFA8, 0xFFFDF4, 0xD2B866, 0xEBD796,
            0x352A04, 0x6E5410,
        ]),
        // Sky.
        action: block_colors_from_hex([
            0xDCEAF6, 0xCADDF0, 0x2F6CA6, 0xF2F8FD, 0xC6DAEE, 0xF9FCFF, 0x8FB3D6, 0xBCD3EA,
            0x0D2A45, 0x2C5781,
        ]),
        // Spearmint.
        timing: block_colors_from_hex([
            0xD6F0E8, 0xC3E8DC, 0x1E8068, 0xEFFAF6, 0xBFE4D7, 0xF7FDFB, 0x7DC1AD, 0xB1DDCE,
            0x08352B, 0x1E6553,
        ]),
        // Birch.
        variable: block_colors_from_hex([
            0xECEBE2, 0xE1E0D4, 0x7A7A66, 0xF8F8F3, 0xDDDCCF, 0xFCFCF9, 0xB5B4A0, 0xD6D5C6,
            0x2B2B20, 0x5C5C4A,
        ]),
        // Wild rose.
        custom: block_colors_from_hex([
            0xF9E0E3, 0xF4CFD4, 0xB23A4B, 0xFEF3F4, 0xF0C9CF, 0xFFFAFA, 0xDE97A1, 0xEEBDC4,
            0x45121B, 0x8A2D3B,
        ]),
    },
};
