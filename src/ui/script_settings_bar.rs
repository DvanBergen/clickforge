mod context_controls;
mod status_strips;

use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, RichText, Sense,
    Stroke, TextEdit, Ui, vec2,
};

use crate::models::validation::MAX_SCRIPT_NAME_CHARS;
use crate::models::{
    CoordinatorSnapshot, CustomBlockDefinition, RecordedClip, ScriptDocument, ScriptMode,
    ValidationReport, inspect_script_validation_with_libraries,
};
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX,
    add_primary_button, build_styled_button, font_family_semibold, palette, rich_bold,
    rich_semibold,
};

use context_controls::render_row_two_context_strip;
use status_strips::{
    render_editor_live_status_pill, render_emergency_stop_banner, render_inline_setup_strip,
    render_unsaved_live_draft_strip,
};

const SCRIPT_NAME_INPUT_WIDTH_PX: f32 = 196.0;
const SCRIPT_NAME_MIN_WIDTH_PX: f32 = 96.0;
const COMPACT_ROW_WIDTH_THRESHOLD_PX: f32 = 760.0;
const COMPACT_STOPPED_ROW_WIDTH_THRESHOLD_PX: f32 = 850.0;
const ROW_ONE_STACK_THRESHOLD_PX: f32 = 670.0;
const ROW_ONE_STACK_STOPPED_THRESHOLD_PX: f32 = 750.0;
const ROW_ONE_STACK_DIRTY_THRESHOLD_PX: f32 = 790.0;
const ROW_ONE_RESERVED_WIDE_PX: f32 = 576.0;
const ROW_ONE_RESERVED_WIDE_STOPPED_PX: f32 = 650.0;
const ROW_ONE_RESERVED_COMPACT_PX: f32 = 486.0;
const ROW_ONE_RESERVED_COMPACT_STOPPED_PX: f32 = 560.0;
const STACKED_MODE_PILL_RESERVE_PX: f32 = 150.0;
const SCRIPT_NAME_FONT_SIZE_PX: f32 = 15.5;
pub(crate) const HEADER_CONTROL_HEIGHT_PX: f32 = 28.0;
pub(crate) const INLINE_STRIP_BUTTON_HEIGHT_PX: f32 = 22.0;
const SEGMENT_INNER_RADIUS_PX: u8 = CORNER_RADIUS_PILL_PX.saturating_sub(3);

/// Identifies which hotkey binding control is actively awaiting a keyboard press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCaptureTarget {
    KillSwitch,
    ArmToggle,
}

/// Read-only context projection passed into `render_script_settings_bar`.
pub struct ScriptSettingsBarState<'frame> {
    pub custom_blocks: &'frame [CustomBlockDefinition],
    pub recordings: &'frame [RecordedClip],
    pub last_synced_script: Option<&'frame ScriptDocument>,
    pub is_dirty: bool,
    pub is_export_confirm_pending: bool,
    pub active_key_capture: Option<KeyCaptureTarget>,
    pub snapshot: &'frame CoordinatorSnapshot,
}

/// Actions emitted by the top script configuration and safety gate bar.
#[derive(Debug, Clone)]
pub enum SettingsBarAction {
    OpenTargetPicker,
    SetScopeGlobal,
    BeginKeyCapture(KeyCaptureTarget),
    CancelKeyCapture,
    ClearArmToggleKey,
    SaveActiveScript,
    RevertActiveScript,
    ToggleActiveScriptEnabled(bool),
    OpenActiveDashboard,
    EmergencyStopAll,
    ClearEmergencyStop,
    MarkActiveScriptDirty,
    ExportToRust,
}

/// Renders the calm 2-row script header, context strip, and inline setup/safety strips.
pub fn render_script_settings_bar(
    ui: &mut Ui,
    active_script: Option<&mut ScriptDocument>,
    bar_state: &ScriptSettingsBarState<'_>,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let Some(script) = active_script else {
        render_empty_settings_bar(ui, bar_state.snapshot, emitted_actions);
        return;
    };

    let validation_report = inspect_script_validation_with_libraries(
        script,
        bar_state.custom_blocks,
        bar_state.recordings,
    );
    let is_valid = validation_report.is_valid();
    let snapshot = bar_state.snapshot;
    let has_unsaved_live_draft = script.is_enabled && bar_state.is_dirty;

    let row_width_px = ui.available_width();
    let is_compact_row = row_width_px < COMPACT_ROW_WIDTH_THRESHOLD_PX
        || (snapshot.is_emergency_stopped && row_width_px < COMPACT_STOPPED_ROW_WIDTH_THRESHOLD_PX);

    render_row_one_header(
        ui,
        script,
        bar_state,
        &validation_report,
        row_width_px,
        emitted_actions,
    );

    ui.add_space(6.0);
    paint_subtle_horizontal_divider(ui);
    ui.add_space(6.0);

    render_row_two_context_strip(
        ui,
        script,
        bar_state,
        &validation_report,
        row_width_px,
        is_compact_row,
        emitted_actions,
    );

    if snapshot.is_emergency_stopped {
        ui.add_space(6.0);
        render_emergency_stop_banner(ui, snapshot.emergency_stop_count, emitted_actions);
    }

    if has_unsaved_live_draft {
        ui.add_space(6.0);
        render_unsaved_live_draft_strip(
            ui,
            &validation_report,
            bar_state.last_synced_script.is_some(),
            emitted_actions,
        );
    }

    if !is_valid {
        ui.add_space(6.0);
        render_inline_setup_strip(ui, &validation_report, emitted_actions);
    }
}

fn render_row_one_header(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    bar_state: &ScriptSettingsBarState<'_>,
    validation_report: &ValidationReport,
    row_width_px: f32,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let is_valid = validation_report.is_valid();
    let is_stopped = bar_state.snapshot.is_emergency_stopped;
    let has_unsaved_live_draft = script.is_enabled && bar_state.is_dirty;
    let is_compact_row = row_width_px < COMPACT_ROW_WIDTH_THRESHOLD_PX
        || (is_stopped && row_width_px < COMPACT_STOPPED_ROW_WIDTH_THRESHOLD_PX);
    let stack_threshold_px = if is_stopped {
        ROW_ONE_STACK_STOPPED_THRESHOLD_PX
    } else if has_unsaved_live_draft {
        ROW_ONE_STACK_DIRTY_THRESHOLD_PX
    } else {
        ROW_ONE_STACK_THRESHOLD_PX
    };
    let should_stack_row_one = row_width_px < stack_threshold_px;

    if should_stack_row_one {
        let stacked_name_width_px = (row_width_px - STACKED_MODE_PILL_RESERVE_PX)
            .clamp(SCRIPT_NAME_MIN_WIDTH_PX, SCRIPT_NAME_INPUT_WIDTH_PX);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
            render_inline_script_name_field(ui, script, stacked_name_width_px, emitted_actions);
            render_mode_segmented_pill(ui, &mut script.mode, true, emitted_actions);
        });
        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
            render_action_buttons_ltr(
                ui,
                script,
                bar_state,
                is_valid,
                validation_report,
                emitted_actions,
            );
        });
        return;
    }

    let reserved_width_px = match (is_compact_row, is_stopped) {
        (true, true) => ROW_ONE_RESERVED_COMPACT_STOPPED_PX,
        (true, false) => ROW_ONE_RESERVED_COMPACT_PX,
        (false, true) => ROW_ONE_RESERVED_WIDE_STOPPED_PX,
        (false, false) => ROW_ONE_RESERVED_WIDE_PX,
    };
    let desired_name_width_px = (row_width_px - reserved_width_px)
        .clamp(SCRIPT_NAME_MIN_WIDTH_PX, SCRIPT_NAME_INPUT_WIDTH_PX);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        render_inline_script_name_field(ui, script, desired_name_width_px, emitted_actions);
        render_mode_segmented_pill(ui, &mut script.mode, is_compact_row, emitted_actions);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            render_action_buttons_rtl(
                ui,
                script,
                bar_state,
                is_valid,
                validation_report,
                emitted_actions,
            );
        });
    });
}

fn render_empty_settings_bar(
    ui: &mut Ui,
    snapshot: &CoordinatorSnapshot,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("No active script selected.")
                .size(FONT_SIZE_BODY_PX)
                .color(palette().text_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            render_stop_all_button(ui, snapshot.is_emergency_stopped, emitted_actions);
        });
    });
}

fn render_inline_script_name_field(
    ui: &mut Ui,
    script: &mut ScriptDocument,
    desired_name_width_px: f32,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let name_edit_id = Id::unique(("script_header_name_edit", script.id.as_str()));
    let hover_memory_id = Id::unique(("script_header_name_hovered", script.id.as_str()));
    let is_focused = ui.ctx().memory(|memory| memory.has_focus(name_edit_id));
    let was_hovered = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(hover_memory_id))
        .unwrap_or(false);

    let (fill_color, border_color) = if is_focused {
        (palette().surface_code, palette().accent_primary)
    } else if was_hovered {
        (palette().surface_elevated, palette().border_subtle)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT)
    };

    let frame_response = Frame::NONE
        .fill(fill_color)
        .stroke(Stroke::new(1.0, border_color))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            let text_response = ui.add(
                TextEdit::singleline(&mut script.name)
                    .id(name_edit_id)
                    .frame(Frame::NONE)
                    .char_limit(MAX_SCRIPT_NAME_CHARS)
                    .font(FontId::new(
                        SCRIPT_NAME_FONT_SIZE_PX,
                        font_family_semibold(),
                    ))
                    .desired_width(desired_name_width_px)
                    .hint_text("Untitled script"),
            );
            if text_response.changed() {
                emitted_actions.push(SettingsBarAction::MarkActiveScriptDirty);
            }
            text_response
        });

    let is_hovered = frame_response.response.hovered() || frame_response.inner.hovered();
    ui.ctx()
        .data_mut(|data| data.insert_temp(hover_memory_id, is_hovered));
}

fn render_mode_segmented_pill(
    ui: &mut Ui,
    mode: &mut ScriptMode,
    is_compact_row: bool,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let mode_choices = if is_compact_row {
        [
            (ScriptMode::VisualBlocks, "Blocks", "Visual Blocks mode"),
            (ScriptMode::AdvancedRust, "Rust", "Advanced Rust mode"),
        ]
    } else {
        [
            (
                ScriptMode::VisualBlocks,
                "Visual Blocks",
                "Visual Blocks mode",
            ),
            (
                ScriptMode::AdvancedRust,
                "Advanced Rust",
                "Advanced Rust mode",
            ),
        ]
    };

    Frame::NONE
        .fill(palette().bg_canvas)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_PILL_PX))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (candidate_mode, label_text, tooltip_text) in mode_choices {
                    let is_selected = *mode == candidate_mode;
                    let (label, fill, border) = if is_selected {
                        (
                            rich_semibold(label_text, FONT_SIZE_SMALL_PX, palette().text_primary),
                            palette().surface_hover,
                            palette().border_strong,
                        )
                    } else {
                        (
                            RichText::new(label_text)
                                .size(FONT_SIZE_SMALL_PX)
                                .color(palette().text_muted),
                            Color32::TRANSPARENT,
                            Color32::TRANSPARENT,
                        )
                    };
                    let button = build_styled_button(
                        label,
                        fill,
                        border,
                        SEGMENT_INNER_RADIUS_PX,
                        vec2(0.0, INLINE_STRIP_BUTTON_HEIGHT_PX),
                    );
                    let response = ui.add(button);
                    let clicked = if is_compact_row {
                        response.on_hover_text(tooltip_text).clicked()
                    } else {
                        response.clicked()
                    };
                    if clicked && !is_selected {
                        *mode = candidate_mode;
                        emitted_actions.push(SettingsBarAction::MarkActiveScriptDirty);
                    }
                }
            });
        });
}

fn render_action_buttons_rtl(
    ui: &mut Ui,
    script: &ScriptDocument,
    bar_state: &ScriptSettingsBarState<'_>,
    is_valid: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    render_stop_all_button(ui, bar_state.snapshot.is_emergency_stopped, emitted_actions);
    render_editor_live_status_pill(
        ui,
        script,
        bar_state.last_synced_script,
        bar_state.is_dirty,
        validation_report,
        bar_state.snapshot,
        emitted_actions,
    );
    render_enable_button(
        ui,
        script,
        is_valid,
        bar_state.is_dirty,
        validation_report,
        emitted_actions,
    );
    render_save_button(
        ui,
        is_valid,
        bar_state.is_dirty,
        validation_report,
        emitted_actions,
    );
}

fn render_action_buttons_ltr(
    ui: &mut Ui,
    script: &ScriptDocument,
    bar_state: &ScriptSettingsBarState<'_>,
    is_valid: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    render_save_button(
        ui,
        is_valid,
        bar_state.is_dirty,
        validation_report,
        emitted_actions,
    );
    render_enable_button(
        ui,
        script,
        is_valid,
        bar_state.is_dirty,
        validation_report,
        emitted_actions,
    );
    render_editor_live_status_pill(
        ui,
        script,
        bar_state.last_synced_script,
        bar_state.is_dirty,
        validation_report,
        bar_state.snapshot,
        emitted_actions,
    );
    render_stop_all_button(ui, bar_state.snapshot.is_emergency_stopped, emitted_actions);
}

fn render_enable_button(
    ui: &mut Ui,
    script: &ScriptDocument,
    is_valid: bool,
    is_dirty: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let first_issue = validation_report
        .issues
        .first()
        .map(|issue| issue.message.as_str())
        .unwrap_or("Resolve setup issues first.");

    let (enable_label, enable_fill, enable_ink, enable_border) = if script.is_enabled {
        (
            "Enabled",
            palette().status_running_tint,
            palette().status_running_ink,
            palette().status_running,
        )
    } else {
        (
            "Enable",
            palette().surface_elevated,
            palette().text_primary,
            palette().border_strong,
        )
    };
    let can_toggle_enable = is_valid || script.is_enabled;
    let enable_response = ui.add_enabled(
        can_toggle_enable,
        build_styled_button(
            rich_semibold(enable_label, FONT_SIZE_SMALL_PX, enable_ink),
            enable_fill,
            enable_border,
            CORNER_RADIUS_PILL_PX,
            vec2(72.0, HEADER_CONTROL_HEIGHT_PX),
        ),
    );
    if enable_response.clicked() {
        emitted_actions.push(SettingsBarAction::ToggleActiveScriptEnabled(
            !script.is_enabled,
        ));
    }
    if !can_toggle_enable {
        enable_response.on_disabled_hover_text(format!("Cannot enable: {first_issue}"));
    } else if !is_valid && script.is_enabled {
        enable_response.on_hover_text(format!(
            "Disable script without saving invalid draft ({first_issue})"
        ));
    } else if is_dirty && script.is_enabled {
        enable_response.on_hover_text("Disable script (keeps unsaved edits as a draft)");
    }
}

fn render_save_button(
    ui: &mut Ui,
    is_valid: bool,
    is_dirty: bool,
    validation_report: &ValidationReport,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let first_issue = validation_report
        .issues
        .first()
        .map(|issue| issue.message.as_str())
        .unwrap_or("Resolve setup issues first.");

    let save_label = if is_dirty { "Save *" } else { "Save" };
    let save_response = if is_dirty && is_valid {
        add_primary_button(
            ui,
            rich_semibold(
                save_label,
                FONT_SIZE_SMALL_PX,
                palette().accent_ink_on_solid,
            ),
            vec2(64.0, HEADER_CONTROL_HEIGHT_PX),
        )
    } else {
        ui.add_enabled(
            is_valid,
            build_styled_button(
                rich_semibold(save_label, FONT_SIZE_SMALL_PX, palette().text_muted),
                Color32::TRANSPARENT,
                palette().border_subtle,
                CORNER_RADIUS_SM_PX,
                vec2(64.0, HEADER_CONTROL_HEIGHT_PX),
            ),
        )
    };
    if save_response.clicked() {
        emitted_actions.push(SettingsBarAction::SaveActiveScript);
    }
    if !is_valid {
        save_response.on_disabled_hover_text(format!("Cannot save: {first_issue}"));
    } else {
        let hint = if is_dirty {
            "Save script changes (Ctrl+S)"
        } else {
            "All changes saved (Ctrl+S)"
        };
        save_response.on_hover_text(hint);
    }
}

fn render_stop_all_button(
    ui: &mut Ui,
    is_emergency_stopped: bool,
    emitted_actions: &mut Vec<SettingsBarAction>,
) {
    let stop_button = Button::new(rich_bold(
        "STOP ALL",
        FONT_SIZE_SMALL_PX,
        palette().status_danger_ink_on_solid,
    ))
    .fill(palette().status_danger_solid)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
    .min_size(vec2(80.0, HEADER_CONTROL_HEIGHT_PX));
    if ui
        .add(stop_button)
        .on_hover_text(
            "Immediately halt every running script, release grabs, and release all virtual inputs",
        )
        .clicked()
    {
        emitted_actions.push(SettingsBarAction::EmergencyStopAll);
    }

    if is_emergency_stopped
        && ui
            .add(build_styled_button(
                rich_semibold("Resume", FONT_SIZE_SMALL_PX, palette().accent_primary),
                palette().accent_tint,
                palette().accent_primary,
                CORNER_RADIUS_SM_PX,
                vec2(0.0, HEADER_CONTROL_HEIGHT_PX),
            ))
            .on_hover_text("Clear emergency stop latch so enabled scripts can arm again")
            .clicked()
    {
        emitted_actions.push(SettingsBarAction::ClearEmergencyStop);
    }
}

fn paint_subtle_horizontal_divider(ui: &mut Ui) {
    let available_width_px = ui.available_width();
    let (divider_rect, _) = ui.allocate_exact_size(vec2(available_width_px, 1.0), Sense::hover());
    ui.painter().line_segment(
        [divider_rect.left_center(), divider_rect.right_center()],
        Stroke::new(1.0, palette().border_subtle),
    );
}
