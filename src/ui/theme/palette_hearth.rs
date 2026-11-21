//! Autumn Hearth (`AppTheme::AutumnHearth`): warm charcoal and terracotta ember dark palette.
//!
//! Every neutral (`bg_*`, `surface_*`, `border_*`, `text_*`, `row_hover_fill`, `canvas_grid_dot`,
//! `status_idle`) satisfies `R >= G >= B`, carrying zero cool blue-slate cast. Elevated hover
//! (`#2E2421`) and strong border (`#7C655D`) are calibrated so terracotta ember (`#E06B3E`)
//! clears WCAG 2.1 AA (`>= 4.5:1`) on every interactive surface and strong borders clear `>= 3.0:1`.

use super::palette::{
    CategoryPalettes, ThemePalette, block_colors_from_hex, color_from_hex, color_from_hex_alpha,
    drop_shadow,
};

/// Warm charcoal and terracotta ember dark theme palette.
pub const AUTUMN_HEARTH_PALETTE: ThemePalette = ThemePalette {
    is_dark: true,
    bg_canvas: color_from_hex(0x171312),
    surface_panel: color_from_hex(0x201A18),
    surface_elevated: color_from_hex(0x271F1D),
    surface_hover: color_from_hex(0x2E2421),
    surface_code: color_from_hex(0x14100F),
    row_hover_fill: color_from_hex(0x2B2220),
    border_subtle: color_from_hex(0x423531),
    border_strong: color_from_hex(0x7C655D),
    text_primary: color_from_hex(0xF4ECE8),
    text_muted: color_from_hex(0xBAA9A1),
    accent_primary: color_from_hex(0xE06B3E),
    accent_primary_hover: color_from_hex(0xEC7E54),
    accent_tint: color_from_hex(0x331D15),
    accent_ink_on_solid: color_from_hex(0x160D0A),
    status_running: color_from_hex(0x77AC5C),
    status_running_ink: color_from_hex(0x9ECF80),
    status_running_tint: color_from_hex(0x1D2818),
    status_warning: color_from_hex(0xF0A64A),
    status_warning_tint: color_from_hex(0x382412),
    status_danger_solid: color_from_hex(0xA6322D),
    status_danger_border: color_from_hex(0xD95962),
    status_danger_ink: color_from_hex(0xF5848C),
    status_danger_tint: color_from_hex(0x3B191B),
    status_danger_ink_on_solid: color_from_hex(0xFFF5F2),
    status_info_ink: color_from_hex(0x8BC5C2),
    status_idle: color_from_hex(0x8C7971),
    syntax_keyword: color_from_hex(0xEE875C),
    syntax_type: color_from_hex(0x8BC5C2),
    syntax_string: color_from_hex(0xB0CF84),
    syntax_comment: color_from_hex(0xA08D85),
    syntax_number: color_from_hex(0xF3B96A),
    syntax_macro: color_from_hex(0xE896A8),
    syntax_function: color_from_hex(0xF4D396),
    canvas_grid_dot: color_from_hex(0x362C29),
    modal_backdrop: color_from_hex_alpha(0x0D0908, 172),
    card_top_highlight: color_from_hex_alpha(0xFFE8DD, 20),
    block_chip_idle_overlay: color_from_hex_alpha(0x000000, 78),
    block_chip_hover_overlay: color_from_hex_alpha(0xFFFFFF, 44),
    drop_pocket_ready_fill: color_from_hex_alpha(0x331D15, 180),
    drop_pocket_idle_fill: color_from_hex_alpha(0x201A18, 155),
    card_shadow: drop_shadow(2, 10, color_from_hex_alpha(0x000000, 100)),
    window_shadow: drop_shadow(8, 24, color_from_hex_alpha(0x000000, 156)),
    popup_shadow: drop_shadow(6, 16, color_from_hex_alpha(0x000000, 134)),
    blocks: CategoryPalettes {
        // Burnt sienna ember.
        trigger: block_colors_from_hex([
            0x4E2516, 0x5E2E1C, 0xE06B3E, 0xF0926B, 0x401E12, 0x26120A, 0x964526, 0x66301C,
            0xFFF2EC, 0xEFC2B0,
        ]),
        // Harvest ochre.
        control: block_colors_from_hex([
            0x473313, 0x563F18, 0xD69C3A, 0xE9BC62, 0x3A290F, 0x241908, 0x8F6722, 0x5D4419,
            0xFFF7E6, 0xE8CFA0,
        ]),
        // Twilight slate-blue, kept cool so Action stays distinct from Trigger and Control.
        action: block_colors_from_hex([
            0x1C2E44, 0x243A55, 0x6296C9, 0x8AB6E2, 0x162537, 0x0F1A27, 0x3B648F, 0x28476B,
            0xEEF5FD, 0xBACFE6,
        ]),
        // Pine sage.
        timing: block_colors_from_hex([
            0x183830, 0x20473D, 0x50AF96, 0x78CBB5, 0x132E27, 0x0C1F1A, 0x2E7462, 0x215246,
            0xEAF8F4, 0xAEDAD0,
        ]),
        // Smoked hearth clay.
        variable: block_colors_from_hex([
            0x352925, 0x42342F, 0xA48B81, 0xC0A89F, 0x2B211E, 0x1E1715, 0x705B53, 0x4B3B36,
            0xF6EEEB, 0xD5C2BB,
        ]),
        // Autumn cranberry.
        custom: block_colors_from_hex([
            0x4B1F28, 0x5B2632, 0xDF687B, 0xF08F9F, 0x3D1820, 0x260F14, 0x943E4D, 0x642A36,
            0xFFF0F3, 0xEDBAC4,
        ]),
    },
};
