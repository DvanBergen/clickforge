use egui::{
    Align, Checkbox, Color32, CornerRadius, Frame, Layout, Margin, Popup, PopupCloseBehavior,
    RichText, Stroke, Ui, vec2,
};

use crate::models::{ScriptDocument, ScriptMode, TargetScope, ValidationReport};
use crate::ui::script_settings_bar::status_strips::has_kill_switch_collision;
use crate::ui::script_settings_bar::{
    HEADER_CONTROL_HEIGHT_PX, KeyCaptureTarget, ScriptSettingsBarState, SettingsBarAction,
};
use crate::ui::theme::{
    CORNER_RADIUS_MD_PX, CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX,
    FONT_SIZE_SMALL_PX, build_styled_button, palette, rich_mono, rich_mono_bold, rich_semibold,
    truncate_display_text,
};

const ROW_TWO_WRAP_THRESHOLD_PX: f32 = 720.0;
const CONTEXT_CHIP_HEIGHT_PX: f32 = 25.0;
const MAX_TARGET_LABEL_CHARS_WIDE: usize = 22;
const MAX_TARGET_LABEL_CHARS_COMPACT: usize = 14;
const OPTIONS_POPOVER_WIDTH_PX: f32 = 284.0;

/// Renders Row 2 of the script header containing target, Kill-Switch, Arm Toggle, and Options.
pub(super) fn render_row_two_context_strip(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    bar_state: &ScriptSettingsBarState<'_>,
    validation_report: &ValidationReport,
    row_width_px: f32,
    is_compact_row: bool,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let max_target_chars = if is_compact_row {
        MAX_TARGET_LABEL_CHARS_COMPACT
    } else {
        MAX_TARGET_LABEL_CHARS_WIDE
    };
    let should_wrap_row_two =
        row_width_px < ROW_TWO_WRAP_THRESHOLD_PX || bar_state.active_key_capture.is_some();

    if should_wrap_row_two {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
            render_target_chip(ui, &script.target_scope, max_target_chars, emitted_actions);
            render_kill_switch_badge(
                ui,
                script,
                validation_report,
                bar_state.active_key_capture,
                emitted_actions,
            );
            render_arm_toggle_badge(ui, script, bar_state.active_key_capture, emitted_actions);
            render_options_popover_button(
                ui,
                script,
                bar_state.is_export_confirm_pending,
                emitted_actions,
            );
        });
        return;
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        render_target_chip(ui, &script.target_scope, max_target_chars, emitted_actions);
        render_kill_switch_badge(
            ui,
            script,
            validation_report,
            bar_state.active_key_capture,
            emitted_actions,
        );
        render_arm_toggle_badge(ui, script, bar_state.active_key_capture, emitted_actions);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_options_popover_button(
                ui,
                script,
                bar_state.is_export_confirm_pending,
                emitted_actions,
            );
        });
    });
}

fn render_target_chip(
    ui: &mut Ui,
    target_scope: &TargetScope,
    max_target_chars: usize,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let (chip_text, fill, ink, border, hover_detail) = match target_scope {
        TargetScope::Global => (
            "Scope: Global".to_string(),
            palette().surface_elevated,
            palette().text_primary,
            palette().border_subtle,
            "Active in any focused window. Click to attach a game window or process.".to_string(),
        ),
        TargetScope::SelectedGame(rule) if rule.has_match_criteria() => (
            format!(
                "Game: {}",
                truncate_display_text(&rule.display_name, max_target_chars)
            ),
            palette().surface_elevated,
            palette().text_primary,
            palette().border_strong,
            format!(
                "Scoped to '{}'. Click to change target window or process.",
                rule.display_name
            ),
        ),
        TargetScope::SelectedGame(_) => (
            "Game: Attach Target...".to_string(),
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
            "Selected Game scope needs a target window or process. Click to open Target Picker."
                .to_string(),
        ),
    };

    let target_button = build_styled_button(
        rich_semibold(chip_text, FONT_SIZE_SMALL_PX, ink),
        fill,
        border,
        CORNER_RADIUS_PILL_PX,
        vec2(0.0, CONTEXT_CHIP_HEIGHT_PX),
    );
    if ui.add(target_button).on_hover_text(hover_detail).clicked() {
        emitted_actions.push(SettingsBarAction::OpenTargetPicker);
    }
}

fn render_kill_switch_badge(
    ui: &mut Ui,
    script: &ScriptDocument,
    validation_report: &ValidationReport,
    active_key_capture: Option<KeyCaptureTarget>,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let is_capturing = active_key_capture == Some(KeyCaptureTarget::KillSwitch);
    let has_conflict = has_kill_switch_collision(validation_report);
    let (label_text, fill, ink, border) = match (is_capturing, script.kill_switch_key, has_conflict)
    {
        (true, _, _) => (
            "Kill: Press key (Esc)".to_string(),
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
        ),
        (false, Some(key), true) => (
            format!("Kill: {} (Conflict)", key.display_label()),
            palette().status_danger_tint,
            palette().status_danger_ink,
            palette().status_danger_border,
        ),
        (false, Some(key), false) => (
            format!("Kill: {}", key.display_label()),
            palette().surface_elevated,
            palette().text_primary,
            palette().border_strong,
        ),
        (false, None, _) => (
            "Kill: Unset".to_string(),
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
        ),
    };

    let button = build_styled_button(
        rich_mono_bold(label_text, FONT_SIZE_SMALL_PX, ink),
        fill,
        border,
        CORNER_RADIUS_PILL_PX,
        vec2(0.0, CONTEXT_CHIP_HEIGHT_PX),
    );
    let tooltip = "Mandatory Hard Kill-Switch key. Pressing it immediately halts all scripts and releases every held input.";
    if ui.add(button).on_hover_text(tooltip).clicked() {
        emitted_actions.push(if is_capturing {
            SettingsBarAction::CancelKeyCapture
        } else {
            SettingsBarAction::BeginKeyCapture(KeyCaptureTarget::KillSwitch)
        });
    }
}

fn render_arm_toggle_badge(
    ui: &mut Ui,
    script: &ScriptDocument,
    active_key_capture: Option<KeyCaptureTarget>,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let is_capturing = active_key_capture == Some(KeyCaptureTarget::ArmToggle);
    let (label_text, fill, ink, border) = match (is_capturing, script.arm_toggle_key) {
        (true, _) => (
            "Arm: Press key (Esc)".to_string(),
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
        ),
        (false, Some(key)) => (
            format!("Arm: {}", key.display_label()),
            palette().surface_elevated,
            palette().text_primary,
            palette().border_subtle,
        ),
        (false, None) => (
            "Arm: None".to_string(),
            Color32::TRANSPARENT,
            palette().text_muted,
            palette().border_subtle,
        ),
    };

    let arm_button = build_styled_button(
        rich_mono(label_text, FONT_SIZE_SMALL_PX, ink),
        fill,
        border,
        CORNER_RADIUS_PILL_PX,
        vec2(0.0, CONTEXT_CHIP_HEIGHT_PX),
    );
    if ui
        .add(arm_button)
        .on_hover_text("Optional hotkey to toggle whether this script is armed while enabled")
        .clicked()
    {
        emitted_actions.push(if is_capturing {
            SettingsBarAction::CancelKeyCapture
        } else {
            SettingsBarAction::BeginKeyCapture(KeyCaptureTarget::ArmToggle)
        });
    }

    if script.arm_toggle_key.is_some()
        && ui
            .add(build_styled_button(
                rich_semibold("×", FONT_SIZE_SMALL_PX, palette().text_muted),
                Color32::TRANSPARENT,
                palette().border_subtle,
                CORNER_RADIUS_PILL_PX,
                vec2(22.0, CONTEXT_CHIP_HEIGHT_PX),
            ))
            .on_hover_text("Clear optional Arm Toggle key")
            .clicked()
    {
        emitted_actions.push(SettingsBarAction::ClearArmToggleKey);
    }
}

fn render_options_popover_button(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    is_export_confirm_pending: bool,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let border_color = if script.intercept_trigger_input || is_export_confirm_pending {
        palette().border_strong
    } else {
        palette().border_subtle
    };
    let button_response = ui
        .add(build_styled_button(
            rich_semibold("Options ▾", FONT_SIZE_SMALL_PX, palette().text_primary),
            palette().surface_elevated,
            border_color,
            CORNER_RADIUS_SM_PX,
            vec2(0.0, CONTEXT_CHIP_HEIGHT_PX),
        ))
        .on_hover_text("Trigger interception, scope switching, and Rust export options");

    let popover_frame = Frame::NONE
        .fill(palette().surface_panel)
        .stroke(Stroke::new(1.0, palette().border_strong))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_MD_PX))
        .shadow(ui.style().visuals.popup_shadow)
        .inner_margin(Margin::same(12));

    Popup::from_toggle_button_response(&button_response)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(6.0)
        .width(OPTIONS_POPOVER_WIDTH_PX)
        .frame(popover_frame)
        .show(|ui| {
            render_options_popover_body(ui, script, is_export_confirm_pending, emitted_actions);
        });
}

fn render_options_popover_body(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    is_export_confirm_pending: bool,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let intercept_response = ui.add(Checkbox::new(
        &mut script.intercept_trigger_input,
        rich_semibold(
            "Intercept Trigger",
            FONT_SIZE_BODY_PX,
            palette().text_primary,
        ),
    ));
    if intercept_response.changed() {
        emitted_actions.push(SettingsBarAction::MarkActiveScriptDirty);
    }
    ui.add_space(2.0);
    ui.label(
        RichText::new(
            "Grabs the physical mouse via EVIOCGRAB while armed and focused so same-button loops work on Wayland/Proton. Auto-releases on focus loss or Kill-Switch.",
        )
        .size(FONT_SIZE_SMALL_PX)
        .color(palette().text_muted),
    );
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    let full_width_px = ui.available_width();
    let (scope_label, scope_action) = match script.target_scope {
        TargetScope::SelectedGame(_) => {
            ("Switch to Global Scope", SettingsBarAction::SetScopeGlobal)
        }
        TargetScope::Global => (
            "Target Selected Game...",
            SettingsBarAction::OpenTargetPicker,
        ),
    };
    if ui
        .add(build_styled_button(
            rich_semibold(scope_label, FONT_SIZE_SMALL_PX, palette().text_primary),
            palette().surface_elevated,
            palette().border_subtle,
            CORNER_RADIUS_SM_PX,
            vec2(full_width_px, HEADER_CONTROL_HEIGHT_PX),
        ))
        .clicked()
    {
        emitted_actions.push(scope_action);
        ui.close();
    }

    if script.mode == ScriptMode::VisualBlocks {
        ui.add_space(6.0);
        let (export_label, export_fill, export_ink, export_border) = if is_export_confirm_pending {
            (
                "Confirm Overwrite Rust",
                palette().accent_tint,
                palette().accent_primary,
                palette().accent_primary,
            )
        } else {
            (
                "Export Visual Blocks to Rust",
                palette().surface_elevated,
                palette().text_primary,
                palette().border_strong,
            )
        };
        if ui
            .add(build_styled_button(
                rich_semibold(export_label, FONT_SIZE_SMALL_PX, export_ink),
                export_fill,
                export_border,
                CORNER_RADIUS_SM_PX,
                vec2(full_width_px, HEADER_CONTROL_HEIGHT_PX),
            ))
            .on_hover_text("Generate equivalent clickforge_sdk Rust code and open Advanced Rust")
            .clicked()
        {
            emitted_actions.push(SettingsBarAction::ExportToRust);
            ui.close();
        }
    }
}
