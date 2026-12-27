use egui::{Align, CornerRadius, Frame, Label, Layout, Margin, RichText, Sense, Stroke, Ui, vec2};

use crate::models::{
    ScriptDocument, ScriptExecutionPhase, ScriptRuntimeStatus, TargetScope, ValidationReport,
    inspect_script_validation_with_libraries,
};
use crate::ui::active_dashboard::script_recipe::{
    paint_metadata_glyph_pill, render_script_recipe_strip,
};
use crate::ui::active_dashboard::status_classifier::{
    classify_script_live_status, resolve_effective_live_script,
};
use crate::ui::active_dashboard::{
    ActiveDashboardAction, ActiveDashboardViewModel, HERO_BUTTON_HEIGHT_PX, paint_left_state_bar,
};
use crate::ui::glyphs::GlyphKind;
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, CardTone, FONT_SIZE_BODY_PX, FONT_SIZE_HEADING_PX,
    FONT_SIZE_SMALL_PX, add_primary_button, add_primary_cta, build_card_frame, build_styled_button,
    paint_card_top_highlight, palette, render_badge_pill, rich_bold, rich_mono_bold, rich_semibold,
    truncate_display_text,
};

const CARD_TITLE_FONT_SIZE_PX: f32 = 15.0;
const CARD_BADGE_FONT_SIZE_PX: f32 = 11.5;
const CARD_CONTROL_HEIGHT_PX: f32 = 28.0;
const TOGGLE_BUTTON_MIN_WIDTH_PX: f32 = 58.0;
const COMPACT_CARD_WIDTH_THRESHOLD_PX: f32 = 720.0;
const EXTRA_BADGE_CARD_WRAP_THRESHOLD_PX: f32 = 860.0;
const MAX_CARD_TITLE_CHARS_WIDE: usize = 28;
const MAX_CARD_TITLE_CHARS_COMPACT: usize = 16;
const MAX_TARGET_PILL_CHARS: usize = 24;

/// Renders the grouped Enabled and Disabled/Standby script status card sections.
pub(crate) fn render_grouped_script_sections(
    ui: &mut Ui,
    view_model: &ActiveDashboardViewModel<'_>,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    if view_model.scripts.is_empty() {
        render_zero_scripts_card(ui, emitted_actions);
        return;
    }

    let enabled_scripts: Vec<&ScriptDocument> = view_model
        .scripts
        .iter()
        .filter(|script| script.is_enabled)
        .collect();
    let disabled_scripts: Vec<&ScriptDocument> = view_model
        .scripts
        .iter()
        .filter(|script| !script.is_enabled)
        .collect();

    render_section_heading(ui, "Enabled Scripts", enabled_scripts.len());
    ui.add_space(8.0);
    if enabled_scripts.is_empty() {
        let empty_card_response = build_card_frame(CardTone::Resting).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("No scripts are enabled yet. Turn any script ON below to arm it.")
                    .size(FONT_SIZE_BODY_PX)
                    .color(palette().text_muted),
            );
        });
        paint_card_top_highlight(ui.painter(), empty_card_response.response.rect);
    } else {
        for script in enabled_scripts {
            render_script_status_card(ui, script, view_model, emitted_actions);
            ui.add_space(9.0);
        }
    }

    ui.add_space(12.0);
    render_section_heading(ui, "Disabled / Standby Scripts", disabled_scripts.len());
    ui.add_space(8.0);
    if disabled_scripts.is_empty() {
        ui.label(
            RichText::new("Every script is currently enabled above.")
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_muted),
        );
        return;
    }

    for script in disabled_scripts {
        render_script_status_card(ui, script, view_model, emitted_actions);
        ui.add_space(9.0);
    }
}

fn render_section_heading(ui: &mut Ui, title: &str, item_count: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(rich_bold(title, FONT_SIZE_BODY_PX, palette().text_primary));
        render_badge_pill(
            ui,
            &item_count.to_string(),
            palette().surface_elevated,
            palette().text_muted,
            palette().border_subtle,
        );
    });
}

fn render_zero_scripts_card(ui: &mut Ui, emitted_actions: &mut Vec<ActiveDashboardAction>) {
    let card_response = build_card_frame(CardTone::Resting)
        .inner_margin(Margin::same(24))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(rich_bold(
                    "No Scripts Created Yet",
                    FONT_SIZE_HEADING_PX,
                    palette().text_primary,
                ));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Create your first Visual Blocks or Advanced Rust script to arm and monitor it here.",
                    )
                    .size(FONT_SIZE_BODY_PX)
                    .color(palette().text_muted),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let button_row_width_px = 132.0 + 8.0 + 164.0;
                    let side_pad_px = ((ui.available_width() - button_row_width_px) * 0.5).max(0.0);
                    ui.add_space(side_pad_px);
                    if add_primary_cta(ui, "+ New Script", vec2(132.0, HERO_BUTTON_HEIGHT_PX), true)
                        .clicked()
                    {
                        emitted_actions.push(ActiveDashboardAction::OpenNewScriptModal);
                    }
                    let blueprints_button = build_styled_button(
                        rich_semibold(
                            "Browse Blueprints...",
                            FONT_SIZE_BODY_PX,
                            palette().text_primary,
                        ),
                        palette().surface_elevated,
                        palette().border_strong,
                        CORNER_RADIUS_SM_PX,
                        vec2(164.0, HERO_BUTTON_HEIGHT_PX),
                    );
                    if ui
                        .add(blueprints_button)
                        .on_hover_text(
                            "Start from curated Visual Blueprints, Starter Tiles, or Rust Snippets",
                        )
                        .clicked()
                    {
                        emitted_actions.push(ActiveDashboardAction::OpenBlueprintsModal);
                    }
                });
            });
        });
    paint_card_top_highlight(ui.painter(), card_response.response.rect);
}

fn render_script_status_card(
    ui: &mut Ui,
    script: &ScriptDocument,
    view_model: &ActiveDashboardViewModel<'_>,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let validation_report = inspect_script_validation_with_libraries(
        script,
        view_model.custom_blocks,
        view_model.recordings,
    );
    let is_valid = validation_report.is_valid();
    let is_selected = view_model.selected_script_id == Some(script.id.as_str());
    let is_dirty = view_model.dirty_script_ids.contains(&script.id);
    let live_synced_script = view_model.last_synced_scripts_by_id.get(&script.id);
    let status_info = classify_script_live_status(
        script,
        live_synced_script,
        is_dirty,
        &validation_report,
        view_model.snapshot,
    );
    let effective_live_script = resolve_effective_live_script(script, live_synced_script, is_dirty);
    let runtime_status = view_model.snapshot.status_for_script(&script.id);
    let has_unsaved_live_draft = script.is_enabled && is_dirty;

    let is_running =
        runtime_status.is_some_and(|status| status.phase == ScriptExecutionPhase::Running);
    let card_tone = if is_selected {
        CardTone::Selected
    } else if status_info.is_prominent {
        CardTone::Prominent
    } else {
        CardTone::Resting
    };

    let frame_response = build_card_frame(card_tone)
        .inner_margin(Margin {
            left: 16,
            right: 14,
            top: 12,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            render_card_header_row(
                ui,
                script,
                is_valid,
                is_dirty,
                &validation_report,
                &status_info,
                emitted_actions,
            );
            ui.add_space(6.0);
            let explanation_color = if script.is_enabled || !is_valid {
                palette().text_primary
            } else {
                palette().text_muted
            };
            ui.add(
                Label::new(
                    RichText::new(&status_info.explanation)
                        .size(FONT_SIZE_BODY_PX)
                        .color(explanation_color),
                )
                .wrap(),
            );
            if has_unsaved_live_draft {
                ui.add_space(6.0);
                render_unsaved_live_draft_card_bar(
                    ui,
                    &script.id,
                    is_valid,
                    &validation_report,
                    live_synced_script.is_some(),
                    emitted_actions,
                );
            }
            ui.add_space(7.0);
            render_script_recipe_strip(ui, effective_live_script, view_model.custom_blocks);
            ui.add_space(7.0);
            render_card_metadata_pills(ui, effective_live_script, runtime_status);
        });

    let bar_color = if is_selected && !status_info.is_prominent {
        palette().accent_primary
    } else {
        status_info.bar_color
    };
    paint_card_top_highlight(ui.painter(), frame_response.response.rect);
    paint_left_state_bar(ui, frame_response.response.rect, bar_color, is_running);
}

fn render_unsaved_live_draft_card_bar(
    ui: &mut Ui,
    script_id: &str,
    is_draft_valid: bool,
    validation_report: &ValidationReport,
    can_revert: bool,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let message = if is_draft_valid {
        "Unsaved draft: live engine is running the last saved version."
    } else {
        "Unsaved draft (has errors): live engine is running the last saved version."
    };
    let first_issue = validation_report
        .issues
        .first()
        .map(|issue| issue.message.as_str())
        .unwrap_or("Fix draft validation errors before applying.");

    Frame::NONE
        .fill(palette().accent_tint)
        .stroke(Stroke::new(1.0, palette().accent_primary))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                ui.add(
                    Label::new(
                        RichText::new(message)
                            .size(FONT_SIZE_SMALL_PX)
                            .color(palette().text_primary),
                    )
                    .wrap(),
                );
                let save_response = if is_draft_valid {
                    add_primary_button(
                        ui,
                        rich_semibold(
                            "Save & Apply",
                            FONT_SIZE_SMALL_PX,
                            palette().accent_ink_on_solid,
                        ),
                        vec2(0.0, 22.0),
                    )
                } else {
                    let disabled_save = build_styled_button(
                        rich_semibold("Save & Apply", FONT_SIZE_SMALL_PX, palette().text_muted),
                        palette().surface_elevated,
                        palette().border_subtle,
                        CORNER_RADIUS_SM_PX,
                        vec2(0.0, 22.0),
                    );
                    ui.add_enabled(false, disabled_save)
                };
                if save_response.clicked() {
                    emitted_actions.push(ActiveDashboardAction::SaveAndApplyScript(
                        script_id.to_string(),
                    ));
                }
                if !is_draft_valid {
                    save_response.on_disabled_hover_text(format!("Cannot apply: {first_issue}"));
                }

                if can_revert {
                    let revert_button = build_styled_button(
                        rich_semibold("Revert", FONT_SIZE_SMALL_PX, palette().text_primary),
                        palette().surface_elevated,
                        palette().border_strong,
                        CORNER_RADIUS_SM_PX,
                        vec2(0.0, 22.0),
                    );
                    if ui
                        .add(revert_button)
                        .on_hover_text("Discard unsaved edits and restore the live saved version")
                        .clicked()
                    {
                        emitted_actions
                            .push(ActiveDashboardAction::RevertScript(script_id.to_string()));
                    }
                }
            });
        });
}

fn render_card_header_row(
    ui: &mut Ui,
    script: &ScriptDocument,
    is_valid: bool,
    is_dirty: bool,
    validation_report: &ValidationReport,
    status_info: &crate::ui::active_dashboard::status_classifier::ScriptLiveStatusInfo,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let available_width_px = ui.available_width();
    let has_extra_header_badges = !is_valid || (script.is_enabled && is_dirty);
    let should_wrap_header = available_width_px < COMPACT_CARD_WIDTH_THRESHOLD_PX
        || (has_extra_header_badges && available_width_px < EXTRA_BADGE_CARD_WRAP_THRESHOLD_PX);

    if should_wrap_header {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
            render_card_header_left_items(
                ui,
                script,
                is_dirty,
                validation_report,
                status_info,
                MAX_CARD_TITLE_CHARS_COMPACT,
                emitted_actions,
            );
            render_card_header_action_buttons(ui, &script.id, emitted_actions);
        });
        return;
    }

    let max_title_chars = if has_extra_header_badges {
        MAX_CARD_TITLE_CHARS_COMPACT
    } else {
        MAX_CARD_TITLE_CHARS_WIDE
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        render_card_header_left_items(
            ui,
            script,
            is_dirty,
            validation_report,
            status_info,
            max_title_chars,
            emitted_actions,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            render_card_header_action_buttons_rtl(ui, &script.id, emitted_actions);
        });
    });
}

fn render_card_header_left_items(
    ui: &mut Ui,
    script: &ScriptDocument,
    is_dirty: bool,
    validation_report: &ValidationReport,
    status_info: &crate::ui::active_dashboard::status_classifier::ScriptLiveStatusInfo,
    max_title_chars: usize,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let is_valid = validation_report.is_valid();
    render_card_enable_controls(ui, script, is_valid, validation_report, emitted_actions);

    let short_name = truncate_display_text(&script.name, max_title_chars);
    let display_name = if is_dirty {
        format!("{short_name} *")
    } else {
        short_name
    };
    let title_response = ui.add(
        Label::new(rich_bold(
            display_name,
            CARD_TITLE_FONT_SIZE_PX,
            palette().text_primary,
        ))
        .sense(Sense::click()),
    );
    if title_response.clicked() {
        emitted_actions.push(ActiveDashboardAction::SelectScript(script.id.clone()));
    }
    if script.name.chars().count() > max_title_chars {
        title_response.on_hover_text(&script.name);
    }

    Frame::NONE
        .fill(status_info.fill_color)
        .stroke(Stroke::new(1.0, status_info.border_color))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(rich_mono_bold(
                status_info.card_label,
                CARD_BADGE_FONT_SIZE_PX,
                status_info.ink_color,
            ));
        });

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

fn render_card_header_action_buttons(
    ui: &mut Ui,
    script_id: &str,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let target_button = build_styled_button(
        rich_semibold("Target...", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_elevated,
        palette().border_subtle,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, CARD_CONTROL_HEIGHT_PX),
    );
    if ui.add(target_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::OpenTargetPickerForScript(
            script_id.to_string(),
        ));
    }

    let edit_button = build_styled_button(
        rich_semibold("Edit", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_hover,
        palette().border_strong,
        CORNER_RADIUS_SM_PX,
        vec2(58.0, CARD_CONTROL_HEIGHT_PX),
    );
    if ui.add(edit_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::EditScript(script_id.to_string()));
    }
}

fn render_card_header_action_buttons_rtl(
    ui: &mut Ui,
    script_id: &str,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let edit_button = build_styled_button(
        rich_semibold("Edit", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_hover,
        palette().border_strong,
        CORNER_RADIUS_SM_PX,
        vec2(58.0, CARD_CONTROL_HEIGHT_PX),
    );
    if ui.add(edit_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::EditScript(script_id.to_string()));
    }

    let target_button = build_styled_button(
        rich_semibold("Target...", FONT_SIZE_SMALL_PX, palette().text_primary),
        palette().surface_elevated,
        palette().border_subtle,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, CARD_CONTROL_HEIGHT_PX),
    );
    if ui.add(target_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::OpenTargetPickerForScript(
            script_id.to_string(),
        ));
    }
}

fn render_card_enable_controls(
    ui: &mut Ui,
    script: &ScriptDocument,
    is_valid: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<ActiveDashboardAction>,
) {
    let (toggle_text, toggle_fill, toggle_ink, toggle_border) = if script.is_enabled {
        (
            "ON",
            palette().status_running_tint,
            palette().status_running_ink,
            palette().status_running,
        )
    } else {
        (
            "OFF",
            palette().bg_canvas,
            palette().text_muted,
            palette().border_strong,
        )
    };
    let toggle_button = build_styled_button(
        rich_mono_bold(toggle_text, FONT_SIZE_SMALL_PX, toggle_ink),
        toggle_fill,
        toggle_border,
        CORNER_RADIUS_PILL_PX,
        vec2(TOGGLE_BUTTON_MIN_WIDTH_PX, CARD_CONTROL_HEIGHT_PX),
    );
    let can_toggle = is_valid || script.is_enabled;
    let toggle_response = ui.add_enabled(can_toggle, toggle_button);
    if toggle_response.clicked() {
        emitted_actions.push(ActiveDashboardAction::ToggleScriptEnabled {
            script_id: script.id.clone(),
            is_enabled: !script.is_enabled,
        });
    }
    if is_valid {
        let hint = if script.is_enabled {
            "Turn OFF this script"
        } else {
            "Turn ON to arm this script"
        };
        toggle_response.on_hover_text(hint);
        return;
    }

    let first_issue = validation_report
        .issues
        .first()
        .map(|issue| issue.message.as_str())
        .unwrap_or("Script requires setup before enabling.");
    if script.is_enabled {
        toggle_response.on_hover_text(format!(
            "Turn OFF this script (blocked by validation issue: {first_issue})"
        ));
    } else {
        toggle_response.on_disabled_hover_text(format!("Blocked: {first_issue}"));
    }

    let fix_button = build_styled_button(
        rich_semibold(
            "Fix in Editor",
            FONT_SIZE_SMALL_PX,
            palette().accent_primary,
        ),
        palette().accent_tint,
        palette().accent_primary,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, CARD_CONTROL_HEIGHT_PX),
    );
    if ui.add(fix_button).clicked() {
        emitted_actions.push(ActiveDashboardAction::EditScript(script.id.clone()));
    }
}

fn render_card_metadata_pills(
    ui: &mut Ui,
    script: &ScriptDocument,
    runtime_status: Option<&ScriptRuntimeStatus>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);

        let (target_label, target_fill, target_ink, target_border, target_glyph) =
            match &script.target_scope {
                TargetScope::Global => (
                    "Target: Global".to_string(),
                    palette().surface_elevated,
                    palette().text_muted,
                    palette().border_subtle,
                    GlyphKind::TargetCrosshair,
                ),
                TargetScope::SelectedGame(rule) if rule.has_match_criteria() => (
                    format!(
                        "Target: {}",
                        truncate_display_text(&rule.display_name, MAX_TARGET_PILL_CHARS)
                    ),
                    palette().surface_elevated,
                    palette().text_primary,
                    palette().border_subtle,
                    GlyphKind::TargetCrosshair,
                ),
                TargetScope::SelectedGame(_) => (
                    "Target: Unset".to_string(),
                    palette().accent_tint,
                    palette().accent_primary,
                    palette().accent_primary,
                    GlyphKind::WarningTriangle,
                ),
            };
        paint_metadata_glyph_pill(
            ui,
            target_glyph,
            &target_label,
            target_fill,
            target_ink,
            target_border,
        );

        let (kill_label, kill_fill, kill_ink, kill_border, kill_glyph) =
            match script.kill_switch_key {
                Some(key) => (
                    format!("Kill-Switch: {}", key.display_label()),
                    palette().surface_elevated,
                    palette().text_primary,
                    palette().border_subtle,
                    GlyphKind::ShieldKill,
                ),
                None => (
                    "Kill-Switch: Unset".to_string(),
                    palette().accent_tint,
                    palette().accent_primary,
                    palette().accent_primary,
                    GlyphKind::WarningTriangle,
                ),
            };
        paint_metadata_glyph_pill(
            ui,
            kill_glyph,
            &kill_label,
            kill_fill,
            kill_ink,
            kill_border,
        );

        if let Some(arm_key) = script.arm_toggle_key {
            render_badge_pill(
                ui,
                &format!("Arm: {}", arm_key.display_label()),
                palette().surface_elevated,
                palette().text_muted,
                palette().border_subtle,
            );
        }

        if runtime_status.is_some_and(|status| status.is_intercept_grab_active) {
            paint_metadata_glyph_pill(
                ui,
                GlyphKind::CheckMark,
                "Intercept Grab Active",
                palette().status_running_tint,
                palette().status_running_ink,
                palette().status_running,
            );
        }
    });
}
