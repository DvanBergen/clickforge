use egui::{CornerRadius, Frame, Label, Margin, RichText, Stroke, Ui, vec2};

use crate::models::{CoordinatorSnapshot, ScriptDocument, ValidationIssueCode, ValidationReport};
use crate::ui::active_dashboard::classify_script_live_status;
use crate::ui::glyphs::{GlyphKind, allocate_and_paint_glyph};
use crate::ui::script_settings_bar::{
    HEADER_CONTROL_HEIGHT_PX, INLINE_STRIP_BUTTON_HEIGHT_PX, KeyCaptureTarget, SettingsBarAction,
};
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_SMALL_PX, add_primary_button,
    build_styled_button, paint_card_top_highlight, palette, render_badge_pill, rich_mono_bold,
    rich_semibold,
};

const MAX_INLINE_VALIDATION_ISSUES: usize = 2;
const STRIP_GLYPH_SIZE_PX: f32 = 13.0;

/// Renders the clickable live runtime status pill beside the Editor Enable toggle.
pub(crate) fn render_editor_live_status_pill(
    ui: &mut Ui,
    script: &ScriptDocument,
    last_synced_script: Option<&ScriptDocument>,
    is_dirty: bool,
    validation_report: &ValidationReport,
    snapshot: &CoordinatorSnapshot,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let status_info = classify_script_live_status(
        script,
        last_synced_script,
        is_dirty,
        validation_report,
        snapshot,
    );
    let pill_button = build_styled_button(
        rich_mono_bold(
            status_info.compact_label,
            FONT_SIZE_SMALL_PX,
            status_info.ink_color,
        ),
        status_info.fill_color,
        status_info.border_color,
        CORNER_RADIUS_PILL_PX,
        vec2(0.0, HEADER_CONTROL_HEIGHT_PX),
    );
    let tooltip = if script.is_enabled && is_dirty {
        format!(
            "{}\nUnsaved draft: live engine is running the last saved version.\nClick to open the Active live dashboard.",
            status_info.explanation
        )
    } else {
        format!(
            "{}\nClick to open the Active live dashboard.",
            status_info.explanation
        )
    };
    if ui.add(pill_button).on_hover_text(tooltip).clicked() {
        emitted_actions.push(SettingsBarAction::OpenActiveDashboard);
    }

    if script.is_enabled && is_dirty {
        render_badge_pill(
            ui,
            "Unsaved changes",
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
        );
    }
}

/// Renders the calm amber banner explaining that an enabled script has unsaved edits not yet applied live.
pub(crate) fn render_unsaved_live_draft_strip(
    ui: &mut Ui,
    validation_report: &ValidationReport,
    can_revert: bool,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let is_valid = validation_report.is_valid();
    let message = if is_valid {
        "Unsaved draft: live engine is running the last saved version."
    } else {
        "Unsaved draft (has errors): live engine is running the last saved version."
    };
    let first_issue = validation_report
        .issues
        .first()
        .map(|issue| issue.message.as_str())
        .unwrap_or("Fix draft validation errors before applying.");

    let strip_response = Frame::NONE
        .fill(palette().accent_tint)
        .stroke(Stroke::new(1.0, palette().accent_primary))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                allocate_and_paint_glyph(
                    ui,
                    STRIP_GLYPH_SIZE_PX,
                    GlyphKind::WarningTriangle,
                    palette().accent_primary,
                );
                render_badge_pill(
                    ui,
                    "Unsaved changes",
                    palette().surface_elevated,
                    palette().accent_primary,
                    palette().accent_primary,
                );
                ui.add(
                    Label::new(
                        RichText::new(message)
                            .size(FONT_SIZE_SMALL_PX)
                            .color(palette().text_primary),
                    )
                    .wrap(),
                );
                let save_response = if is_valid {
                    add_primary_button(
                        ui,
                        rich_semibold(
                            "Save & Apply",
                            FONT_SIZE_SMALL_PX,
                            palette().accent_ink_on_solid,
                        ),
                        vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                    )
                } else {
                    let disabled_save = build_styled_button(
                        rich_semibold("Save & Apply", FONT_SIZE_SMALL_PX, palette().text_muted),
                        palette().surface_elevated,
                        palette().border_subtle,
                        CORNER_RADIUS_SM_PX,
                        vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                    );
                    ui.add_enabled(false, disabled_save)
                };
                if save_response.clicked() {
                    emitted_actions.push(SettingsBarAction::SaveActiveScript);
                }
                if !is_valid {
                    save_response.on_disabled_hover_text(format!("Cannot apply: {first_issue}"));
                }
                if can_revert
                    && ui
                        .add(build_styled_button(
                            rich_semibold("Revert", FONT_SIZE_SMALL_PX, palette().text_primary),
                            palette().surface_elevated,
                            palette().border_strong,
                            CORNER_RADIUS_SM_PX,
                            vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                        ))
                        .on_hover_text("Discard unsaved edits and restore the live saved version")
                        .clicked()
                {
                    emitted_actions.push(SettingsBarAction::RevertActiveScript);
                }
            });
        });
    paint_card_top_highlight(ui.painter(), strip_response.response.rect);
}

/// Renders the red Emergency Stop notification strip with a quick Clear Stop button.
pub(crate) fn render_emergency_stop_banner(
    ui: &mut Ui,
    emergency_stop_count: u64,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let strip_response = Frame::NONE
        .fill(palette().status_danger_tint)
        .stroke(Stroke::new(1.0, palette().status_danger_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                allocate_and_paint_glyph(
                    ui,
                    STRIP_GLYPH_SIZE_PX,
                    GlyphKind::ShieldKill,
                    palette().status_danger_ink,
                );
                ui.add(
                    Label::new(rich_semibold(
                        format!(
                            "Emergency Stop active (count: {emergency_stop_count}). All scripts are halted and inputs released."
                        ),
                        FONT_SIZE_SMALL_PX,
                        palette().status_danger_ink,
                    ))
                    .wrap(),
                );
                if ui
                    .add(build_styled_button(
                        rich_semibold("Clear Stop", FONT_SIZE_SMALL_PX, palette().text_primary),
                        palette().surface_elevated,
                        palette().border_strong,
                        CORNER_RADIUS_SM_PX,
                        vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                    ))
                    .clicked()
                {
                    emitted_actions.push(SettingsBarAction::ClearEmergencyStop);
                }
            });
        });
    paint_card_top_highlight(ui.painter(), strip_response.response.rect);
}

/// Renders the inline validation/setup guidance strip with one-click remediation buttons.
pub(crate) fn render_inline_setup_strip(
    ui: &mut Ui,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let needs_kill_switch = validation_report.has_issue(ValidationIssueCode::MissingKillSwitchKey)
        || has_kill_switch_collision(validation_report);
    let needs_target = validation_report.has_issue(ValidationIssueCode::InvalidSelectedGameTarget);
    let is_setup_only = validation_report.issues.iter().all(|issue| {
        matches!(
            issue.code,
            ValidationIssueCode::MissingKillSwitchKey
                | ValidationIssueCode::InvalidSelectedGameTarget
        )
    });

    let (strip_fill, strip_border, badge_label, badge_fill, badge_ink, badge_border) =
        if is_setup_only {
            (
                palette().surface_elevated,
                palette().border_strong,
                "Setup",
                palette().accent_tint,
                palette().accent_primary,
                palette().accent_primary,
            )
        } else {
            (
                palette().status_danger_tint,
                palette().status_danger_border,
                "Safety Gate",
                palette().status_danger_solid,
                palette().status_danger_ink_on_solid,
                palette().status_danger_solid,
            )
        };

    let strip_response = Frame::NONE
        .fill(strip_fill)
        .stroke(Stroke::new(1.0, strip_border))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                let (strip_glyph, strip_glyph_color) = if is_setup_only {
                    (GlyphKind::Sliders, palette().accent_primary)
                } else {
                    (GlyphKind::WarningTriangle, palette().status_danger_ink)
                };
                allocate_and_paint_glyph(ui, STRIP_GLYPH_SIZE_PX, strip_glyph, strip_glyph_color);
                render_badge_pill(ui, badge_label, badge_fill, badge_ink, badge_border);
                let summary_response = ui.add(
                    Label::new(
                        RichText::new(build_concise_validation_summary(validation_report))
                            .size(FONT_SIZE_SMALL_PX)
                            .color(palette().text_primary),
                    )
                    .wrap(),
                );
                if validation_report.issues.len() > MAX_INLINE_VALIDATION_ISSUES {
                    summary_response.on_hover_text(validation_report.summary_messages().join("\n"));
                }
                if needs_kill_switch
                    && ui
                        .add(build_styled_button(
                            rich_semibold(
                                "Bind Kill-Switch",
                                FONT_SIZE_SMALL_PX,
                                palette().accent_primary,
                            ),
                            palette().accent_tint,
                            palette().accent_primary,
                            CORNER_RADIUS_SM_PX,
                            vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                        ))
                        .clicked()
                {
                    emitted_actions.push(SettingsBarAction::BeginKeyCapture(
                        KeyCaptureTarget::KillSwitch,
                    ));
                }
                if needs_target
                    && ui
                        .add(build_styled_button(
                            rich_semibold(
                                "Attach Target",
                                FONT_SIZE_SMALL_PX,
                                palette().text_primary,
                            ),
                            palette().surface_hover,
                            palette().border_strong,
                            CORNER_RADIUS_SM_PX,
                            vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                        ))
                        .clicked()
                {
                    emitted_actions.push(SettingsBarAction::OpenTargetPicker);
                }
            });
        });
    paint_card_top_highlight(ui.painter(), strip_response.response.rect);
}

/// Returns true if the script's Kill-Switch key collides with any trigger, arm, or action key.
pub(crate) fn has_kill_switch_collision(validation_report: &ValidationReport) -> bool {
    validation_report.has_issue(ValidationIssueCode::KillSwitchCollidesWithTriggerKey)
        || validation_report.has_issue(ValidationIssueCode::KillSwitchCollidesWithArmToggleKey)
        || validation_report.has_issue(ValidationIssueCode::KillSwitchCollidesWithEmittedKey)
        || validation_report.has_issue(ValidationIssueCode::KillSwitchCollidesWithConditionKey)
        || validation_report.has_issue(ValidationIssueCode::KillSwitchCollision)
}

fn build_concise_validation_summary(validation_report: &ValidationReport) -> String {
    let mut parts: Vec<String> = validation_report
        .issues
        .iter()
        .take(MAX_INLINE_VALIDATION_ISSUES)
        .map(|issue| issue.message.clone())
        .collect();
    if validation_report.issues.len() > MAX_INLINE_VALIDATION_ISSUES {
        let hidden_count = validation_report
            .issues
            .len()
            .saturating_sub(MAX_INLINE_VALIDATION_ISSUES);
        parts.push(format!("+{hidden_count} more"));
    }
    parts.join("; ")
}
