//! WCAG 2.1 contrast enforcement for all ClickForge theme palettes.
//!
//! Rust port of the design blueprint's contrast script, so every palette edit is checked in CI.

use egui::Color32;

use crate::models::AppTheme;

use super::palette::{BlockVisualColors, ThemePalette, active_theme, palette_for};
use super::palette_hearth::AUTUMN_HEARTH_PALETTE;
use super::palette_meadow::NATURE_LIGHT_PALETTE;
use super::palette_mocha::MOCHA_DARK_PALETTE;
use super::visuals::{apply_clickforge_themes, switch_egui_theme};

/// WCAG 2.1 AA minimum for normal text.
const MIN_TEXT_CONTRAST_RATIO: f64 = 4.5;
/// WCAG 2.1 AAA minimum, required for primary body and block text.
const MIN_PRIMARY_TEXT_CONTRAST_RATIO: f64 = 7.0;
/// WCAG 2.1 minimum for non-text UI components (borders, status dots).
const MIN_NON_TEXT_CONTRAST_RATIO: f64 = 3.0;
/// Decorative canvas grid dots only need to stay faintly visible.
const MIN_DECORATIVE_CONTRAST_RATIO: f64 = 1.25;

const SRGB_LINEAR_THRESHOLD: f64 = 0.039_28;
const SRGB_LINEAR_DIVISOR: f64 = 12.92;
const SRGB_GAMMA_OFFSET: f64 = 0.055;
const SRGB_GAMMA_SCALE: f64 = 1.055;
const SRGB_GAMMA_EXPONENT: f64 = 2.4;
const LUMINANCE_RED_WEIGHT: f64 = 0.2126;
const LUMINANCE_GREEN_WEIGHT: f64 = 0.7152;
const LUMINANCE_BLUE_WEIGHT: f64 = 0.0722;
const CONTRAST_FLARE_OFFSET: f64 = 0.05;
const MAX_CHANNEL_VALUE: f64 = 255.0;

struct ContrastAudit {
    theme_name: &'static str,
    failures: Vec<String>,
    checked_pair_count: usize,
}

impl ContrastAudit {
    fn new(theme_name: &'static str) -> Self {
        Self {
            theme_name,
            failures: Vec::new(),
            checked_pair_count: 0,
        }
    }

    fn require(&mut self, label: &str, foreground: Color32, background: Color32, minimum: f64) {
        self.checked_pair_count += 1;
        let ratio = contrast_ratio(foreground, background);
        if ratio >= minimum {
            return;
        }
        self.failures.push(format!(
            "{}: {label} is {ratio:.2}:1, needs >= {minimum:.1}:1",
            self.theme_name
        ));
    }
}

fn channel_luminance(channel_byte: u8) -> f64 {
    let srgb_value = f64::from(channel_byte) / MAX_CHANNEL_VALUE;
    if srgb_value <= SRGB_LINEAR_THRESHOLD {
        return srgb_value / SRGB_LINEAR_DIVISOR;
    }
    ((srgb_value + SRGB_GAMMA_OFFSET) / SRGB_GAMMA_SCALE).powf(SRGB_GAMMA_EXPONENT)
}

fn relative_luminance(color: Color32) -> f64 {
    LUMINANCE_RED_WEIGHT * channel_luminance(color.r())
        + LUMINANCE_GREEN_WEIGHT * channel_luminance(color.g())
        + LUMINANCE_BLUE_WEIGHT * channel_luminance(color.b())
}

fn contrast_ratio(foreground: Color32, background: Color32) -> f64 {
    let foreground_luminance = relative_luminance(foreground);
    let background_luminance = relative_luminance(background);
    let lighter = foreground_luminance.max(background_luminance);
    let darker = foreground_luminance.min(background_luminance);
    (lighter + CONTRAST_FLARE_OFFSET) / (darker + CONTRAST_FLARE_OFFSET)
}

fn named_surfaces(theme_palette: &ThemePalette) -> [(&'static str, Color32); 4] {
    [
        ("bg_canvas", theme_palette.bg_canvas),
        ("surface_panel", theme_palette.surface_panel),
        ("surface_elevated", theme_palette.surface_elevated),
        ("surface_hover", theme_palette.surface_hover),
    ]
}

fn audit_inks_on_surfaces(audit: &mut ContrastAudit, theme_palette: &ThemePalette) {
    let inks = [
        (
            "text_primary",
            theme_palette.text_primary,
            MIN_PRIMARY_TEXT_CONTRAST_RATIO,
        ),
        (
            "text_muted",
            theme_palette.text_muted,
            MIN_TEXT_CONTRAST_RATIO,
        ),
        (
            "accent_primary",
            theme_palette.accent_primary,
            MIN_TEXT_CONTRAST_RATIO,
        ),
        (
            "status_info_ink",
            theme_palette.status_info_ink,
            MIN_TEXT_CONTRAST_RATIO,
        ),
        (
            "status_danger_ink",
            theme_palette.status_danger_ink,
            MIN_TEXT_CONTRAST_RATIO,
        ),
        (
            "status_running_ink",
            theme_palette.status_running_ink,
            MIN_TEXT_CONTRAST_RATIO,
        ),
    ];
    for (surface_name, surface_color) in named_surfaces(theme_palette) {
        for (ink_name, ink_color, minimum) in inks {
            audit.require(
                &format!("{ink_name} on {surface_name}"),
                ink_color,
                surface_color,
                minimum,
            );
        }
    }
}

fn audit_paired_tokens(audit: &mut ContrastAudit, theme_palette: &ThemePalette) {
    let primary_pairs = [
        (
            "text_primary on row_hover_fill",
            theme_palette.row_hover_fill,
        ),
        ("text_primary on surface_code", theme_palette.surface_code),
        ("text_primary on accent_tint", theme_palette.accent_tint),
    ];
    for (label, background) in primary_pairs {
        audit.require(
            label,
            theme_palette.text_primary,
            background,
            MIN_PRIMARY_TEXT_CONTRAST_RATIO,
        );
    }
    let text_pairs = [
        (
            "accent_primary on accent_tint",
            theme_palette.accent_primary,
            theme_palette.accent_tint,
        ),
        (
            "accent_ink_on_solid on accent_primary",
            theme_palette.accent_ink_on_solid,
            theme_palette.accent_primary,
        ),
        (
            "accent_ink_on_solid on accent_primary_hover",
            theme_palette.accent_ink_on_solid,
            theme_palette.accent_primary_hover,
        ),
        (
            "status_running_ink on status_running_tint",
            theme_palette.status_running_ink,
            theme_palette.status_running_tint,
        ),
        (
            "status_warning on status_warning_tint",
            theme_palette.status_warning,
            theme_palette.status_warning_tint,
        ),
        (
            "status_warning on surface_panel",
            theme_palette.status_warning,
            theme_palette.surface_panel,
        ),
        (
            "status_danger_ink on status_danger_tint",
            theme_palette.status_danger_ink,
            theme_palette.status_danger_tint,
        ),
        (
            "status_danger_ink_on_solid on status_danger_solid",
            theme_palette.status_danger_ink_on_solid,
            theme_palette.status_danger_solid,
        ),
    ];
    for (label, foreground, background) in text_pairs {
        audit.require(label, foreground, background, MIN_TEXT_CONTRAST_RATIO);
    }
    let non_text_components = [
        ("border_strong", theme_palette.border_strong),
        ("status_running", theme_palette.status_running),
        ("status_idle", theme_palette.status_idle),
        ("accent_primary", theme_palette.accent_primary),
    ];
    for (component_name, component_color) in non_text_components {
        audit.require(
            &format!("{component_name} on surface_panel (non-text)"),
            component_color,
            theme_palette.surface_panel,
            MIN_NON_TEXT_CONTRAST_RATIO,
        );
    }
    audit.require(
        "canvas_grid_dot on bg_canvas (decorative)",
        theme_palette.canvas_grid_dot,
        theme_palette.bg_canvas,
        MIN_DECORATIVE_CONTRAST_RATIO,
    );
}

fn audit_syntax_tokens(audit: &mut ContrastAudit, theme_palette: &ThemePalette) {
    let token_minimum = if theme_palette.is_dark {
        MIN_PRIMARY_TEXT_CONTRAST_RATIO
    } else {
        MIN_TEXT_CONTRAST_RATIO
    };
    let syntax_tokens = [
        (
            "syntax_keyword",
            theme_palette.syntax_keyword,
            token_minimum,
        ),
        ("syntax_type", theme_palette.syntax_type, token_minimum),
        ("syntax_string", theme_palette.syntax_string, token_minimum),
        (
            "syntax_comment",
            theme_palette.syntax_comment,
            MIN_TEXT_CONTRAST_RATIO,
        ),
        ("syntax_number", theme_palette.syntax_number, token_minimum),
        ("syntax_macro", theme_palette.syntax_macro, token_minimum),
        (
            "syntax_function",
            theme_palette.syntax_function,
            token_minimum,
        ),
    ];
    for (token_name, token_color, minimum) in syntax_tokens {
        audit.require(
            &format!("{token_name} on surface_code"),
            token_color,
            theme_palette.surface_code,
            minimum,
        );
    }
}

fn audit_block_category(
    audit: &mut ContrastAudit,
    category_name: &str,
    block_colors: &BlockVisualColors,
    canvas_color: Color32,
) {
    let backgrounds = [
        ("fill", block_colors.fill),
        ("fill_hover", block_colors.fill_hover),
        ("pill_well_bg", block_colors.pill_well_bg),
        ("badge_bg", block_colors.badge_bg),
        ("spine_fill", block_colors.spine_fill),
    ];
    for (background_name, background_color) in backgrounds {
        audit.require(
            &format!("block {category_name} text_primary on {background_name}"),
            block_colors.text_primary,
            background_color,
            MIN_PRIMARY_TEXT_CONTRAST_RATIO,
        );
        audit.require(
            &format!("block {category_name} text_muted on {background_name}"),
            block_colors.text_muted,
            background_color,
            MIN_TEXT_CONTRAST_RATIO,
        );
    }
    audit.require(
        &format!("block {category_name} border on bg_canvas (non-text)"),
        block_colors.border,
        canvas_color,
        MIN_NON_TEXT_CONTRAST_RATIO,
    );
}

fn audit_theme(theme_name: &'static str, theme_palette: &ThemePalette) -> ContrastAudit {
    let mut audit = ContrastAudit::new(theme_name);
    audit_inks_on_surfaces(&mut audit, theme_palette);
    audit_paired_tokens(&mut audit, theme_palette);
    audit_syntax_tokens(&mut audit, theme_palette);
    let categories = [
        ("Trigger", theme_palette.blocks.trigger),
        ("Control", theme_palette.blocks.control),
        ("Action", theme_palette.blocks.action),
        ("Timing", theme_palette.blocks.timing),
        ("Variable", theme_palette.blocks.variable),
        ("Custom", theme_palette.blocks.custom),
    ];
    for (category_name, block_colors) in categories {
        audit_block_category(
            &mut audit,
            category_name,
            &block_colors,
            theme_palette.bg_canvas,
        );
    }
    audit
}

fn assert_audit_passes(audit: &ContrastAudit) {
    assert!(
        audit.failures.is_empty(),
        "{} WCAG failures:\n{}",
        audit.failures.len(),
        audit.failures.join("\n")
    );
}

#[test]
fn contrast_ratio_matches_wcag_reference_values() {
    let black_on_white = contrast_ratio(Color32::BLACK, Color32::WHITE);
    assert!((black_on_white - 21.0).abs() < 1e-9);
    let identical = contrast_ratio(Color32::WHITE, Color32::WHITE);
    assert!((identical - 1.0).abs() < 1e-9);
}

#[test]
fn mocha_dark_palette_meets_every_wcag_pair() {
    let audit = audit_theme("Roast Mocha", &MOCHA_DARK_PALETTE);
    assert_audit_passes(&audit);
    assert_eq!(audit.checked_pair_count, 113);
}

#[test]
fn nature_light_palette_meets_every_wcag_pair() {
    let audit = audit_theme("Meadow Grove", &NATURE_LIGHT_PALETTE);
    assert_audit_passes(&audit);
    assert_eq!(audit.checked_pair_count, 113);
}

fn assert_warm_neutrals_have_zero_cool_cast(
    theme_name: &'static str,
    theme_palette: &ThemePalette,
) {
    let neutrals = [
        ("bg_canvas", theme_palette.bg_canvas),
        ("surface_panel", theme_palette.surface_panel),
        ("surface_elevated", theme_palette.surface_elevated),
        ("surface_hover", theme_palette.surface_hover),
        ("surface_code", theme_palette.surface_code),
        ("row_hover_fill", theme_palette.row_hover_fill),
        ("border_subtle", theme_palette.border_subtle),
        ("border_strong", theme_palette.border_strong),
        ("text_primary", theme_palette.text_primary),
        ("text_muted", theme_palette.text_muted),
        ("canvas_grid_dot", theme_palette.canvas_grid_dot),
        ("status_idle", theme_palette.status_idle),
    ];
    for (neutral_name, neutral_color) in neutrals {
        assert!(
            neutral_color.r() >= neutral_color.g() && neutral_color.g() >= neutral_color.b(),
            "{theme_name} neutral {neutral_name} {neutral_color:?} must satisfy R >= G >= B"
        );
    }
}

#[test]
fn autumn_hearth_palette_meets_every_wcag_pair() {
    let audit = audit_theme("Autumn Hearth", &AUTUMN_HEARTH_PALETTE);
    assert_audit_passes(&audit);
    assert_eq!(audit.checked_pair_count, 113);
    let solid_accent_ratio = contrast_ratio(
        AUTUMN_HEARTH_PALETTE.accent_ink_on_solid,
        AUTUMN_HEARTH_PALETTE.accent_primary,
    );
    assert!(
        solid_accent_ratio >= 5.5,
        "Autumn Hearth accent_ink_on_solid on accent_primary is {solid_accent_ratio:.2}:1, needs >= 5.5:1"
    );
}

#[test]
fn mocha_dark_neutrals_have_zero_cool_cast() {
    assert_warm_neutrals_have_zero_cool_cast("Roast Mocha", &MOCHA_DARK_PALETTE);
}

#[test]
fn autumn_hearth_neutrals_have_zero_cool_cast() {
    assert_warm_neutrals_have_zero_cool_cast("Autumn Hearth", &AUTUMN_HEARTH_PALETTE);
}

#[test]
fn palettes_declare_matching_dark_mode_flags() {
    const {
        assert!(MOCHA_DARK_PALETTE.is_dark);
        assert!(!NATURE_LIGHT_PALETTE.is_dark);
        assert!(AUTUMN_HEARTH_PALETTE.is_dark);
    }
}

#[test]
fn switch_egui_theme_updates_active_palette_and_dark_style_for_all_three_themes() {
    let egui_context = egui::Context::default();
    apply_clickforge_themes(&egui_context, AppTheme::AutumnHearth);
    assert_eq!(active_theme(), AppTheme::AutumnHearth);
    assert_eq!(
        egui_context.global_style().visuals.panel_fill,
        palette_for(AppTheme::AutumnHearth).surface_panel
    );

    switch_egui_theme(&egui_context, AppTheme::NatureLight);
    assert_eq!(active_theme(), AppTheme::NatureLight);
    assert_eq!(
        egui_context.global_style().visuals.panel_fill,
        palette_for(AppTheme::NatureLight).surface_panel
    );

    switch_egui_theme(&egui_context, AppTheme::MochaDark);
    assert_eq!(active_theme(), AppTheme::MochaDark);
    assert_eq!(
        egui_context.global_style().visuals.panel_fill,
        palette_for(AppTheme::MochaDark).surface_panel
    );

    switch_egui_theme(&egui_context, AppTheme::AutumnHearth);
    assert_eq!(active_theme(), AppTheme::AutumnHearth);
    assert_eq!(
        egui_context.global_style().visuals.panel_fill,
        palette_for(AppTheme::AutumnHearth).surface_panel
    );

    switch_egui_theme(&egui_context, AppTheme::MochaDark);
}
