//! Roast Mocha (`AppTheme::MochaDark`): warm espresso dark palette.
//!
//! Every neutral (`bg_*`, `surface_*`, `border_*`, `text_*`, `row_hover_fill`, `canvas_grid_dot`)
//! satisfies `R >= G >= B`, so the theme carries zero cool blue-slate cast. The only cool hue is
//! the Action block category, kept on purpose so Action stays distinct from Timing and Control.

use super::palette::{
    CategoryPalettes, ThemePalette, block_colors_from_hex, color_from_hex, color_from_hex_alpha,
    drop_shadow,
};

/// Warm espresso dark theme palette, the default for new installs.
pub const MOCHA_DARK_PALETTE: ThemePalette = ThemePalette {
    is_dark: true,
    bg_canvas: color_from_hex(0x17110D),
    surface_panel: color_from_hex(0x1F1712),
    surface_elevated: color_from_hex(0x2A1F18),
    surface_hover: color_from_hex(0x36291F),
    surface_code: color_from_hex(0x130E0A),
    row_hover_fill: color_from_hex(0x2E231B),
    border_subtle: color_from_hex(0x3E2F25),
    border_strong: color_from_hex(0x7A6250),
    text_primary: color_from_hex(0xF4EADD),
    text_muted: color_from_hex(0xC2B09C),
    accent_primary: color_from_hex(0xE3A857),
    accent_primary_hover: color_from_hex(0xEDBA73),
    accent_tint: color_from_hex(0x3B2A16),
    accent_ink_on_solid: color_from_hex(0x1E1309),
    status_running: color_from_hex(0x79AD5A),
    status_running_ink: color_from_hex(0x9DCC7B),
    status_running_tint: color_from_hex(0x1F2A18),
    status_warning: color_from_hex(0xF0924F),
    status_warning_tint: color_from_hex(0x3D2414),
    status_danger_solid: color_from_hex(0xA8362E),
    status_danger_border: color_from_hex(0xD2596A),
    status_danger_ink: color_from_hex(0xF27F8A),
    status_danger_tint: color_from_hex(0x3E1A1D),
    status_danger_ink_on_solid: color_from_hex(0xFFFFFF),
    status_info_ink: color_from_hex(0x8FC9C2),
    status_idle: color_from_hex(0x8E7B6A),
    syntax_keyword: color_from_hex(0xE8A75E),
    syntax_type: color_from_hex(0x8FC9C2),
    syntax_string: color_from_hex(0xAECB82),
    syntax_comment: color_from_hex(0xA08A77),
    syntax_number: color_from_hex(0xEE9F80),
    syntax_macro: color_from_hex(0xE2A0A6),
    syntax_function: color_from_hex(0xF2D49B),
    canvas_grid_dot: color_from_hex(0x33271F),
    modal_backdrop: color_from_hex_alpha(0x0C0704, 168),
    card_top_highlight: color_from_hex_alpha(0xFFE8CD, 20),
    block_chip_idle_overlay: color_from_hex_alpha(0x000000, 76),
    block_chip_hover_overlay: color_from_hex_alpha(0xFFFFFF, 44),
    drop_pocket_ready_fill: color_from_hex_alpha(0x3B2A16, 175),
    drop_pocket_idle_fill: color_from_hex_alpha(0x1F1712, 150),
    card_shadow: drop_shadow(2, 10, color_from_hex_alpha(0x000000, 96)),
    window_shadow: drop_shadow(8, 24, color_from_hex_alpha(0x000000, 150)),
    popup_shadow: drop_shadow(6, 16, color_from_hex_alpha(0x000000, 130)),
    blocks: CategoryPalettes {
        // Cinnamon.
        trigger: block_colors_from_hex([
            0x4E2C13, 0x5E3618, 0xD9803A, 0xEDA066, 0x40240F, 0x27160A, 0x8E5222, 0x6A3C18,
            0xFFF3E6, 0xEBC6A2,
        ]),
        // Honey.
        control: block_colors_from_hex([
            0x463614, 0x56431A, 0xCFA040, 0xE3BD62, 0x3A2C10, 0x251C09, 0x8C6C24, 0x5F4A1B,
            0xFFF7E4, 0xE6D1A3,
        ]),
        // Denim.
        action: block_colors_from_hex([
            0x1C3048, 0x243C59, 0x5E93C8, 0x86B2E0, 0x16273B, 0x0F1B2A, 0x3A6390, 0x284A70,
            0xEEF5FD, 0xB8CEE6,
        ]),
        // Mint foam.
        timing: block_colors_from_hex([
            0x183A33, 0x1F4940, 0x4FAE98, 0x76C9B5, 0x13302A, 0x0C211D, 0x2E7566, 0x20554A,
            0xE9F8F4, 0xABD9CD,
        ]),
        // Roast taupe.
        variable: block_colors_from_hex([
            0x352A22, 0x42352B, 0xA08A76, 0xBDA894, 0x2C231C, 0x1E1712, 0x6E5B4C, 0x4D3F34,
            0xF6EEE6, 0xD3C3B3,
        ]),
        // Raspberry.
        custom: block_colors_from_hex([
            0x4B2027, 0x5C2831, 0xDB6A76, 0xEC9099, 0x3E1A20, 0x271013, 0x924049, 0x662C35,
            0xFFF0F1, 0xEBBBC1,
        ]),
    },
};
