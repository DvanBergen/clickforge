use egui::{
    Align, Checkbox, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, PointerButton,
    Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::models::{
    ScriptDocument, ScriptExecutionPhase, TargetScope, inspect_script_validation_with_libraries,
};
use crate::ui::active_dashboard::recipe_builder::build_script_recipe;
use crate::ui::active_dashboard::resolve_effective_live_script;
use crate::ui::sidebar::{
    BadgeColors, SidebarAction, SidebarViewModel, badge_accent_colors, badge_danger_colors,
    badge_hover_action_colors, badge_info_colors, badge_off_colors, badge_running_colors,
    render_mono_badge,
};
use crate::ui::theme::{
    CORNER_RADIUS_SM_PX, FONT_SIZE_BODY_PX, FONT_SIZE_SMALL_PX, current_breathing_pulse_factor,
    palette, phase_status_color, rich_mono, rich_semibold, truncate_display_text, with_alpha,
};

const STATUS_DOT_RADIUS_PX: f32 = 4.0;
const STATUS_DOT_HALO_BASE_EXPAND_PX: f32 = 1.6;
const STATUS_DOT_HALO_PULSE_EXPAND_PX: f32 = 1.8;
const STATUS_DOT_HALO_BASE_ALPHA: f32 = 46.0;
const STATUS_DOT_HALO_PULSE_ALPHA: f32 = 76.0;
const SELECTED_BAR_WIDTH_PX: f32 = 3.0;
const SELECTED_BAR_INSET_Y_PX: f32 = 5.0;
const ROW_ICON_SIZE_PX: f32 = 20.0;
const ESTIMATED_SCRIPT_ROW_HEIGHT_PX: f32 = 50.0;
const TITLE_OVERHEAD_WIDTH_PX: f32 = 54.0;
const TITLE_CHAR_WIDTH_ESTIMATE_PX: f32 = 7.4;
const MIN_SCRIPT_TITLE_CHARS: usize = 8;
const MAX_SCRIPT_TITLE_CHARS: usize = 26;
const SUBTITLE_CHAR_WIDTH_ESTIMATE_PX: f32 = 6.6;
const BADGE_CHAR_WIDTH_ESTIMATE_PX: f32 = 6.8;
const BADGE_PADDING_OVERHEAD_PX: f32 = 14.0;
const HOVER_ACTIONS_OVERHEAD_PX: f32 = 56.0;
const ROW_TWO_SPACING_OVERHEAD_PX: f32 = 12.0;
const MIN_VISIBLE_SUBTITLE_BUDGET_PX: f32 = 28.0;
const MIN_SUBTITLE_CHARS: usize = 4;
const MAX_SUBTITLE_CHARS: usize = 24;

struct ScriptRowContext<'frame> {
    script: &'frame ScriptDocument,
    effective_live_script: &'frame ScriptDocument,
    row_inner_width_px: f32,
    is_dirty: bool,
    is_valid: bool,
    is_row_hovered: bool,
    runtime_phase: ScriptExecutionPhase,
    is_emergency_stopped: bool,
    is_arm_toggle_off: bool,
    is_paused_global_for_self_window: bool,
    first_issue: &'frame str,
}

/// Renders a single script entry card inside the left sidebar rail.
pub(super) fn render_script_row(
    ui: &mut Ui,
    script: &ScriptDocument,
    view_model: &SidebarViewModel<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) {
    let is_selected = view_model.selected_script_id == Some(script.id.as_str());
    let is_dirty = view_model.dirty_script_ids.contains(&script.id);
    let validation_report = inspect_script_validation_with_libraries(
        script,
        view_model.custom_blocks,
        view_model.recordings,
    );
    let is_valid = validation_report.is_valid();
    let live_synced_script = view_model.last_synced_scripts_by_id.get(&script.id);
    let effective_live_script = resolve_effective_live_script(script, live_synced_script, is_dirty);

    let runtime_status = view_model.snapshot.status_for_script(&script.id);
    let runtime_phase = runtime_status
        .map(|status| status.phase)
        .unwrap_or(ScriptExecutionPhase::Disabled);
    let is_arm_toggle_off = script.is_enabled
        && effective_live_script.arm_toggle_key.is_some()
        && !view_model.snapshot.is_emergency_stopped
        && runtime_status.is_some_and(|status| {
            status.phase == ScriptExecutionPhase::Disabled && !status.is_armed_by_toggle
        });
    let is_paused_global_for_self_window = script.is_enabled
        && view_model.snapshot.is_paused_for_self_window
        && effective_live_script.target_scope.is_global();

    // Compute current-frame row bounds from cursor origin + cached height clipped to scroll viewport,
    // avoiding 1-frame stale Y rect hover flicker while scrolling.
    let height_memory_id = Id::unique(("sidebar_script_row_height_px", script.id.as_str()));
    let cached_row_height_px = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(height_memory_id))
        .unwrap_or(ESTIMATED_SCRIPT_ROW_HEIGHT_PX);
    let predicted_row_rect = Rect::from_min_size(
        ui.cursor().min,
        vec2(ui.available_width(), cached_row_height_px),
    );
    let visible_predicted_rect = predicted_row_rect.intersect(ui.clip_rect());
    let is_row_hovered =
        visible_predicted_rect.is_positive() && ui.rect_contains_pointer(visible_predicted_rect);

    let (fill_color, border_color) = match (is_selected, is_row_hovered) {
        (true, _) => (palette().surface_hover, palette().border_strong),
        (false, true) => (palette().row_hover_fill, palette().border_strong),
        (false, false) => (palette().surface_elevated, palette().border_subtle),
    };
    let first_issue = validation_report
        .issues
        .first()
        .map(|issue| issue.message.as_str())
        .unwrap_or("Script requires setup before enabling.");
    let mut did_click_inner = false;

    let frame_response = Frame::NONE
        .fill(fill_color)
        .stroke(Stroke::new(1.0, border_color))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(9, 6))
        .show(ui, |ui| {
            let row_inner_width_px = ui.available_width();
            ui.set_width(row_inner_width_px);
            let row_context = ScriptRowContext {
                script,
                effective_live_script,
                row_inner_width_px,
                is_dirty,
                is_valid,
                is_row_hovered,
                runtime_phase,
                is_emergency_stopped: view_model.snapshot.is_emergency_stopped,
                is_arm_toggle_off,
                is_paused_global_for_self_window,
                first_issue,
            };
            did_click_inner |= render_script_row_top_line(ui, &row_context, emitted_actions);
            ui.add_space(3.0);
            did_click_inner |= render_script_row_bottom_line(ui, &row_context, emitted_actions);
        });

    let row_rect = frame_response.response.rect;
    ui.ctx()
        .data_mut(|data| data.insert_temp(height_memory_id, row_rect.height()));

    if is_selected {
        paint_selected_accent_bar(ui, row_rect);
    }

    frame_response.response.on_hover_ui(|tooltip_ui| {
        let recipe_summary = build_script_recipe(effective_live_script, view_model.custom_blocks);
        tooltip_ui.label(rich_semibold(
            &script.name,
            FONT_SIZE_SMALL_PX,
            palette().text_primary,
        ));
        tooltip_ui.label(rich_mono(
            &recipe_summary.plain_text_flow,
            FONT_SIZE_SMALL_PX,
            palette().accent_primary,
        ));
        tooltip_ui.label(
            RichText::new(recipe_summary.loop_behavior.display_label())
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_muted),
        );
    });

    let visible_row_rect = row_rect.intersect(ui.clip_rect());
    if visible_row_rect.is_positive()
        && ui.rect_contains_pointer(visible_row_rect)
        && !did_click_inner
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let (is_double_clicked, is_single_clicked) = ui.ctx().input(|input| {
            (
                input.pointer.button_double_clicked(PointerButton::Primary),
                input.pointer.primary_clicked(),
            )
        });
        if is_double_clicked {
            emitted_actions.push(SidebarAction::OpenScriptInEditor(script.id.clone()));
        } else if is_single_clicked {
            emitted_actions.push(SidebarAction::SelectScript(script.id.clone()));
        }
    }
}

fn render_script_row_top_line(
    ui: &mut Ui,
    context: &ScriptRowContext<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) -> bool {
    let mut did_click_inner = false;
    let max_title_chars = compute_title_char_limit(context.row_inner_width_px);
    let script = context.script;

    ui.horizontal(|ui| {
        paint_sidebar_status_dot(
            ui,
            phase_status_color(context.runtime_phase),
            context.runtime_phase == ScriptExecutionPhase::Running,
        )
        .on_hover_text(context.runtime_phase.display_label());
        let short_name = truncate_display_text(&script.name, max_title_chars);
        let title_response = ui.label(rich_semibold(
            short_name,
            FONT_SIZE_BODY_PX,
            palette().text_primary,
        ));
        if script.name.chars().count() > max_title_chars {
            title_response.on_hover_text(&script.name);
        }
        if context.is_dirty {
            let dirty_color = if script.is_enabled {
                palette().accent_primary
            } else {
                palette().text_muted
            };
            let dirty_tooltip = if script.is_enabled {
                "Unsaved draft: live engine is running the last saved version."
            } else {
                "Unsaved changes"
            };
            ui.label(rich_semibold("*", FONT_SIZE_BODY_PX, dirty_color))
                .on_hover_text(dirty_tooltip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut is_enabled = script.is_enabled;
            let can_toggle = context.is_valid || script.is_enabled;
            let checkbox = ui.add_enabled(can_toggle, Checkbox::without_text(&mut is_enabled));
            did_click_inner |= checkbox.clicked() || checkbox.changed();
            if checkbox.changed() {
                emitted_actions.push(SidebarAction::ToggleScriptEnabled {
                    script_id: script.id.clone(),
                    is_enabled,
                });
            }
            if !can_toggle {
                checkbox.on_disabled_hover_text(format!("Blocked: {}", context.first_issue));
            } else if !context.is_valid && script.is_enabled {
                checkbox.on_hover_text(format!(
                    "Disable script without saving invalid draft ({})",
                    context.first_issue
                ));
            } else if context.is_dirty && script.is_enabled {
                checkbox.on_hover_text("Disable script (keeps unsaved edits as a draft)");
            } else {
                checkbox.on_hover_text("Enable or disable this script in background");
            }
        });
    });

    did_click_inner
}

fn render_script_row_bottom_line(
    ui: &mut Ui,
    context: &ScriptRowContext<'_>,
    emitted_actions: &mut Vec<SidebarAction>,
) -> bool {
    let mut did_click_inner = false;
    let script = context.script;
    let (badge_text, badge_colors) = phase_badge_spec(
        context.runtime_phase,
        script.is_enabled,
        context.is_valid,
        script.is_enabled && context.is_emergency_stopped,
        context.is_arm_toggle_off,
        context.is_paused_global_for_self_window,
    );
    let max_subtitle_chars = compute_subtitle_char_limit(
        context.row_inner_width_px,
        badge_text.len(),
        context.is_row_hovered,
    );

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let badge_response = render_mono_badge(
            ui,
            badge_text,
            10.0,
            CORNER_RADIUS_SM_PX,
            Margin::symmetric(5, 1),
            badge_colors,
        );
        if script.is_enabled && context.is_dirty {
            let unsaved_note = if context.is_valid {
                "Unsaved draft: live engine is running the last saved version.".to_string()
            } else {
                format!(
                    "Unsaved draft (has errors: {}): live engine is running the last saved version.",
                    context.first_issue
                )
            };
            badge_response.on_hover_text(unsaved_note);
        }

        if max_subtitle_chars > 0 {
            let raw_subtitle = match &context.effective_live_script.target_scope {
                TargetScope::Global => context
                    .effective_live_script
                    .mode
                    .display_label()
                    .to_string(),
                TargetScope::SelectedGame(_) => {
                    context.effective_live_script.target_scope.display_label()
                }
            };
            let subtitle_response = ui.label(
                RichText::new(truncate_display_text(&raw_subtitle, max_subtitle_chars))
                    .size(FONT_SIZE_SMALL_PX)
                    .color(palette().text_muted),
            );
            if raw_subtitle.chars().count() > max_subtitle_chars {
                subtitle_response.on_hover_text(&raw_subtitle);
            }
        }

        if context.is_row_hovered {
            did_click_inner |= render_row_hover_actions(ui, &script.id, emitted_actions);
        }
    });

    did_click_inner
}

fn paint_sidebar_status_dot(ui: &mut Ui, dot_color: Color32, is_running: bool) -> egui::Response {
    let diameter_px = STATUS_DOT_RADIUS_PX * 2.0;
    let (dot_rect, response) =
        ui.allocate_exact_size(vec2(diameter_px, diameter_px), Sense::hover());
    let dot_center = dot_rect.center();
    let painter = ui.painter();
    if is_running {
        let pulse_factor = current_breathing_pulse_factor(ui.ctx());
        let halo_radius_px = STATUS_DOT_RADIUS_PX
            + STATUS_DOT_HALO_BASE_EXPAND_PX
            + STATUS_DOT_HALO_PULSE_EXPAND_PX * pulse_factor;
        let halo_alpha = (STATUS_DOT_HALO_BASE_ALPHA + STATUS_DOT_HALO_PULSE_ALPHA * pulse_factor)
            .round()
            .clamp(0.0, 255.0) as u8;
        painter.circle_filled(
            dot_center,
            halo_radius_px,
            with_alpha(dot_color, halo_alpha),
        );
    }
    painter.circle_filled(dot_center, STATUS_DOT_RADIUS_PX, dot_color);
    response
}

fn paint_selected_accent_bar(ui: &mut Ui, row_rect: Rect) {
    let bar_min = pos2(
        row_rect.left() + 1.0,
        row_rect.top() + SELECTED_BAR_INSET_Y_PX,
    );
    let bar_max = pos2(
        bar_min.x + SELECTED_BAR_WIDTH_PX,
        row_rect.bottom() - SELECTED_BAR_INSET_Y_PX,
    );
    ui.painter().rect_filled(
        Rect::from_min_max(bar_min, bar_max),
        CornerRadius::same(2),
        palette().accent_primary,
    );
}

fn render_row_hover_actions(
    ui: &mut Ui,
    script_id: &str,
    emitted_actions: &mut Vec<SidebarAction>,
) -> bool {
    let mut did_click = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if render_row_icon_button(ui, true, badge_danger_colors(), "Delete script (5 s Undo)") {
            did_click = true;
            emitted_actions.push(SidebarAction::DeleteScript(script_id.to_string()));
        }
        if render_row_icon_button(ui, false, badge_hover_action_colors(), "Duplicate script") {
            did_click = true;
            emitted_actions.push(SidebarAction::DuplicateScript(script_id.to_string()));
        }
    });
    did_click
}

pub(super) fn compute_title_char_limit(row_inner_width_px: f32) -> usize {
    let budget_px = (row_inner_width_px - TITLE_OVERHEAD_WIDTH_PX).max(40.0);
    ((budget_px / TITLE_CHAR_WIDTH_ESTIMATE_PX) as usize)
        .clamp(MIN_SCRIPT_TITLE_CHARS, MAX_SCRIPT_TITLE_CHARS)
}

pub(super) fn compute_subtitle_char_limit(
    row_inner_width_px: f32,
    badge_label_chars: usize,
    is_row_hovered: bool,
) -> usize {
    let badge_width_px =
        (badge_label_chars as f32) * BADGE_CHAR_WIDTH_ESTIMATE_PX + BADGE_PADDING_OVERHEAD_PX;
    let hover_icons_width_px = if is_row_hovered {
        HOVER_ACTIONS_OVERHEAD_PX
    } else {
        0.0
    };
    let remaining_px =
        row_inner_width_px - badge_width_px - hover_icons_width_px - ROW_TWO_SPACING_OVERHEAD_PX;
    if remaining_px < MIN_VISIBLE_SUBTITLE_BUDGET_PX {
        return 0;
    }
    ((remaining_px / SUBTITLE_CHAR_WIDTH_ESTIMATE_PX) as usize)
        .clamp(MIN_SUBTITLE_CHARS, MAX_SUBTITLE_CHARS)
}

pub(super) fn phase_badge_spec(
    phase: ScriptExecutionPhase,
    is_script_enabled: bool,
    is_valid: bool,
    is_emergency_stopped: bool,
    is_arm_toggle_off: bool,
    is_paused_global_for_self_window: bool,
) -> (&'static str, BadgeColors) {
    if is_emergency_stopped || phase == ScriptExecutionPhase::StoppedByKillSwitch {
        return ("STOP", badge_danger_colors());
    }
    match phase {
        ScriptExecutionPhase::Running => return ("RUN", badge_running_colors()),
        ScriptExecutionPhase::Armed => return ("ARMED", badge_running_colors()),
        ScriptExecutionPhase::Compiling => return ("BUILD", badge_info_colors()),
        ScriptExecutionPhase::Error => return ("ERR", badge_danger_colors()),
        ScriptExecutionPhase::WaitingForFocus if is_script_enabled => {
            let label = if is_paused_global_for_self_window {
                "PAUSE"
            } else {
                "WAIT"
            };
            return (label, badge_accent_colors());
        }
        _ => {}
    }
    if is_arm_toggle_off {
        return ("ARM OFF", badge_accent_colors());
    }
    if !is_valid {
        return ("SETUP", badge_accent_colors());
    }
    ("OFF", badge_off_colors())
}

fn render_row_icon_button(
    ui: &mut Ui,
    is_delete_icon: bool,
    (hover_fill, hover_ink, hover_border): BadgeColors,
    tooltip: &str,
) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ROW_ICON_SIZE_PX, ROW_ICON_SIZE_PX), Sense::click());
    let (bg_fill, border, icon_color) = if response.hovered() {
        (hover_fill, hover_border, hover_ink)
    } else {
        (
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            palette().text_muted,
        )
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(CORNER_RADIUS_SM_PX),
        bg_fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let center = rect.center();
    let stroke = Stroke::new(1.2, icon_color);
    if is_delete_icon {
        let (center_x_px, center_y_px) = (center.x, center.y);
        let lid_segment = [
            pos2(center_x_px - 5.0, center_y_px - 3.5),
            pos2(center_x_px + 5.0, center_y_px - 3.5),
        ];
        let handle_segment = [
            pos2(center_x_px - 2.0, center_y_px - 5.2),
            pos2(center_x_px + 2.0, center_y_px - 5.2),
        ];
        painter.line_segment(lid_segment, stroke);
        painter.line_segment(handle_segment, stroke);
        let body = Rect::from_center_size(pos2(center_x_px, center_y_px + 1.0), vec2(7.6, 8.0));
        painter.rect_stroke(body, CornerRadius::same(1), stroke, StrokeKind::Inside);
    } else {
        let back = Rect::from_center_size(pos2(center.x - 1.5, center.y - 1.5), vec2(7.0, 7.0));
        let front = Rect::from_center_size(pos2(center.x + 1.5, center.y + 1.5), vec2(7.0, 7.0));
        painter.rect_stroke(back, CornerRadius::same(1), stroke, StrokeKind::Inside);
        painter.rect_filled(front, CornerRadius::same(1), bg_fill);
        painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
    }
    response.on_hover_text(tooltip).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_running_armed_and_error_badges_are_not_masked_by_invalid_draft() {
        assert_eq!(
            phase_badge_spec(
                ScriptExecutionPhase::Running,
                true,
                false,
                false,
                false,
                false
            )
            .0,
            "RUN"
        );
        assert_eq!(
            phase_badge_spec(
                ScriptExecutionPhase::Armed,
                true,
                false,
                false,
                false,
                false
            )
            .0,
            "ARMED"
        );
        assert_eq!(
            phase_badge_spec(
                ScriptExecutionPhase::Error,
                true,
                false,
                false,
                false,
                false
            )
            .0,
            "ERR"
        );
        assert_eq!(
            phase_badge_spec(
                ScriptExecutionPhase::Disabled,
                false,
                false,
                false,
                false,
                false
            )
            .0,
            "SETUP"
        );
    }

    #[test]
    fn subtitle_char_cap_shrinks_cleanly_for_narrow_hovered_sidebar() {
        let hovered_narrow_caps = compute_subtitle_char_limit(164.0, "ARMED".len(), true);
        let idle_narrow_caps = compute_subtitle_char_limit(164.0, "ARMED".len(), false);
        assert!(hovered_narrow_caps < idle_narrow_caps);
        assert!(hovered_narrow_caps <= 8);

        // Extremely narrow width with wide "ARM OFF" pill hides subtitle while hovered to avoid icon collision.
        assert_eq!(compute_subtitle_char_limit(150.0, "ARM OFF".len(), true), 0);
    }
}
