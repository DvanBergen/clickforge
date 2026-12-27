use clickforge_sdk::KeyCode;
use egui::{
    Color32, CornerRadius, FontId, Frame, Label, Margin, RichText, ScrollArea, Stroke, TextEdit,
    Ui, vec2,
};

use crate::models::{BlockCategory, StatementBlock, StatementKind, TriggerBlock, VisualProgram};
use crate::ui::rust_editor_panel::build_highlighted_rust_layout_job;
use crate::ui::theme::{
    CORNER_RADIUS_PILL_PX, CORNER_RADIUS_SM_PX, FONT_SIZE_CODE_PX, FONT_SIZE_SMALL_PX,
    build_styled_button, category_color, paint_status_dot, palette, render_badge_pill, rich_mono,
    rich_mono_bold, rich_semibold, truncate_display_text,
};

const OUTLINE_INDENT_STEP_PX: f32 = 16.0;
const OUTLINE_DOT_RADIUS_PX: f32 = 3.0;
const OUTLINE_MAX_TEXT_PREVIEW_CHARS: usize = 24;
const MAX_SCRIPT_NAME_CHARS: usize = 120;

const KILL_SWITCH_QUICK_PICKS: [(Option<KeyCode>, &str); 5] = [
    (Some(KeyCode::F8), "F8"),
    (Some(KeyCode::Pause), "Pause"),
    (Some(KeyCode::ScrollLock), "ScrollLock"),
    (Some(KeyCode::F9), "F9"),
    (None, "Bind Later"),
];

/// Renders an indented visual block outline preview for a complete `VisualProgram`.
pub(super) fn render_visual_program_outline_preview(
    ui: &mut Ui,
    blueprint_id: &str,
    program: &VisualProgram,
    max_height_px: f32,
) {
    Frame::NONE
        .fill(palette().surface_code)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt(("blueprint_visual_outline", blueprint_id))
                .max_height(max_height_px)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    render_trigger_outline_row(ui, &program.trigger);
                    render_statement_slice_outline(ui, &program.statements, 1);
                });
        });
}

/// Renders an indented step outline preview for a Starter Custom Tile's statement list.
pub(super) fn render_statement_outline_preview(
    ui: &mut Ui,
    tile_id: &str,
    statements: &[StatementBlock],
    max_height_px: f32,
) {
    Frame::NONE
        .fill(palette().surface_code)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt(("blueprint_tile_outline", tile_id))
                .max_height(max_height_px)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if statements.is_empty() {
                        ui.label(rich_mono(
                            "No steps defined.",
                            FONT_SIZE_SMALL_PX,
                            palette().text_muted,
                        ));
                        return;
                    }
                    render_statement_slice_outline(ui, statements, 0);
                });
        });
}

/// Renders a read-only syntax-highlighted monospace Rust snippet preview inside a scroll box.
pub(super) fn render_rust_code_preview(
    ui: &mut Ui,
    snippet_id: &str,
    source_code: &str,
    preview_height_px: f32,
) {
    let mono_font = FontId::monospace(FONT_SIZE_CODE_PX - 0.5);
    let line_height_px =
        ui.fonts_mut(|fonts| fonts.row_height(&mono_font)) + ui.spacing().extra_text_line_spacing;
    let highlighted_job =
        build_highlighted_rust_layout_job(source_code, &mono_font, line_height_px);

    Frame::NONE
        .fill(palette().surface_code)
        .stroke(Stroke::new(1.0, palette().border_subtle))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_SM_PX))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::both()
                .id_salt(("blueprint_rust_code_preview", snippet_id))
                .max_height(preview_height_px)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(Label::new(highlighted_job).selectable(true));
                });
        });
}

/// Renders the shared Script Name, Execution Scope, and Hard Kill-Switch quick-pick form fields.
pub(super) fn render_script_creation_fields(
    ui: &mut Ui,
    field_salt: &str,
    draft_script_name: &mut String,
    is_selected_game_scope: &mut bool,
    selected_kill_switch_key: &mut Option<KeyCode>,
) {
    ui.label(rich_semibold(
        "Script Name",
        FONT_SIZE_SMALL_PX,
        palette().text_muted,
    ));
    ui.add_space(2.0);
    let name_input = TextEdit::singleline(draft_script_name)
        .id_salt(("blueprint_script_name_input", field_salt))
        .desired_width(f32::INFINITY)
        .char_limit(MAX_SCRIPT_NAME_CHARS)
        .hint_text("Enter script name");
    ui.add(name_input);

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(rich_semibold(
            "Scope:",
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        for (is_game_scope, label_text) in
            [(true, "Selected Game Only"), (false, "Global (Any Window)")]
        {
            if render_choice_chip(ui, label_text, *is_selected_game_scope == is_game_scope) {
                *is_selected_game_scope = is_game_scope;
            }
        }
    });

    ui.add_space(6.0);
    render_kill_switch_quick_picker(ui, selected_kill_switch_key);
}

/// Renders a compact choice chip matching the shared modal control language.
pub(super) fn render_choice_chip(ui: &mut Ui, label_text: &str, is_selected: bool) -> bool {
    let (fill_color, border_color, label_rich) = if is_selected {
        (
            palette().surface_hover,
            palette().accent_primary,
            rich_semibold(label_text, FONT_SIZE_SMALL_PX, palette().text_primary),
        )
    } else {
        (
            palette().surface_elevated,
            palette().border_subtle,
            RichText::new(label_text)
                .size(FONT_SIZE_SMALL_PX)
                .color(palette().text_muted),
        )
    };
    ui.add(build_styled_button(
        label_rich,
        fill_color,
        border_color,
        CORNER_RADIUS_SM_PX,
        vec2(0.0, 24.0),
    ))
    .clicked()
}

fn render_kill_switch_quick_picker(ui: &mut Ui, selected_kill_switch_key: &mut Option<KeyCode>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(rich_semibold(
            "Hard Kill-Switch:",
            FONT_SIZE_SMALL_PX,
            palette().text_muted,
        ));
        render_badge_pill(
            ui,
            "Required before Save / Enable",
            palette().surface_elevated,
            palette().text_muted,
            palette().border_subtle,
        );
    });
    ui.add_space(3.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (candidate_key, chip_label) in KILL_SWITCH_QUICK_PICKS {
            let is_selected = *selected_kill_switch_key == candidate_key;
            let (fill_color, ink_color, border_color) = match (is_selected, candidate_key.is_some())
            {
                (true, true) => (
                    palette().accent_tint,
                    palette().accent_primary,
                    palette().accent_primary,
                ),
                (true, false) => (
                    palette().surface_hover,
                    palette().text_primary,
                    palette().border_strong,
                ),
                (false, _) => (
                    palette().surface_elevated,
                    palette().text_muted,
                    palette().border_subtle,
                ),
            };
            let label = if candidate_key.is_some() {
                rich_mono_bold(chip_label, FONT_SIZE_SMALL_PX, ink_color)
            } else {
                rich_semibold(chip_label, FONT_SIZE_SMALL_PX, ink_color)
            };
            if ui
                .add(build_styled_button(
                    label,
                    fill_color,
                    border_color,
                    CORNER_RADIUS_PILL_PX,
                    vec2(0.0, 24.0),
                ))
                .clicked()
            {
                *selected_kill_switch_key = candidate_key;
            }
        }
    });

    ui.add_space(2.0);
    let (helper_text, helper_color) = match selected_kill_switch_key {
        Some(chosen_key) => (
            format!(
                "Pressing {} immediately halts all scripts and releases every input.",
                chosen_key.display_label()
            ),
            palette().status_running_ink,
        ),
        None => (
            "No Kill-Switch selected yet. Bind one now or in the editor before enabling."
                .to_string(),
            palette().text_muted,
        ),
    };
    ui.label(
        RichText::new(helper_text)
            .size(FONT_SIZE_SMALL_PX - 0.5)
            .color(helper_color),
    );
}

fn render_trigger_outline_row(ui: &mut Ui, trigger: &TriggerBlock) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        paint_status_dot(
            ui,
            category_color(BlockCategory::Trigger),
            OUTLINE_DOT_RADIUS_PX,
        );
        ui.label(rich_semibold(
            format!("When {}", trigger.display_label()),
            FONT_SIZE_SMALL_PX,
            palette().accent_primary,
        ));
    });
}

fn render_statement_slice_outline(ui: &mut Ui, statements: &[StatementBlock], indent_level: usize) {
    for statement in statements {
        render_single_statement_outline(ui, statement, indent_level);
    }
}

fn render_single_statement_outline(ui: &mut Ui, statement: &StatementBlock, indent_level: usize) {
    let dot_color = category_color(statement.kind.category());
    let summary_text = format_statement_outline_line(&statement.kind);
    render_indented_outline_row(
        ui,
        indent_level,
        dot_color,
        &summary_text,
        palette().text_primary,
    );

    let child_indent = indent_level.saturating_add(1);
    match &statement.kind {
        StatementKind::IfThen { then_blocks, .. } => {
            render_statement_slice_outline(ui, then_blocks, child_indent);
        }
        StatementKind::IfThenElse {
            then_blocks,
            else_blocks,
            ..
        } => {
            render_statement_slice_outline(ui, then_blocks, child_indent);
            render_indented_outline_row(
                ui,
                indent_level,
                category_color(BlockCategory::Control),
                "Else",
                palette().text_muted,
            );
            render_statement_slice_outline(ui, else_blocks, child_indent);
        }
        StatementKind::WhileCondition { body_blocks, .. }
        | StatementKind::RepeatCount { body_blocks, .. } => {
            render_statement_slice_outline(ui, body_blocks, child_indent);
        }
        _ => {}
    }
}

fn render_indented_outline_row(
    ui: &mut Ui,
    indent_level: usize,
    dot_color: Color32,
    line_text: &str,
    ink_color: Color32,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if indent_level > 0 {
            ui.add_space((indent_level as f32) * OUTLINE_INDENT_STEP_PX);
        }
        paint_status_dot(ui, dot_color, OUTLINE_DOT_RADIUS_PX);
        ui.label(rich_mono(line_text, FONT_SIZE_SMALL_PX, ink_color));
    });
}

/// Formats a single `StatementKind` into a concise human-readable outline line.
pub(super) fn format_statement_outline_line(statement_kind: &StatementKind) -> String {
    match statement_kind {
        StatementKind::IfThen { condition, .. } => format!("If {}", condition.display_label()),
        StatementKind::IfThenElse { condition, .. } => format!("If {}", condition.display_label()),
        StatementKind::WhileCondition { condition, .. } => {
            format!("While {}", condition.display_label())
        }
        StatementKind::RepeatCount { repeat_count, .. } => format!("Repeat {repeat_count} times"),
        StatementKind::BreakLoop => "Break loop".to_string(),
        StatementKind::StopScript => "Stop script".to_string(),
        StatementKind::DoNothing => "Do nothing".to_string(),
        StatementKind::MouseClick {
            mouse_button,
            hold_duration_ms,
        } => format!(
            "Click {} ({hold_duration_ms} ms)",
            mouse_button.display_label()
        ),
        StatementKind::MouseDown { mouse_button } => {
            format!("Press {} down", mouse_button.display_label())
        }
        StatementKind::MouseUp { mouse_button } => {
            format!("Release {}", mouse_button.display_label())
        }
        StatementKind::MouseHoldWhilePressed {
            button,
            watch_input,
        } => format!(
            "Hold {} while {} held",
            button.display_label(),
            watch_input.display_label()
        ),
        StatementKind::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => format!("Move mouse ({delta_x_px:+} px, {delta_y_px:+} px)"),
        StatementKind::MouseMoveTo { x_px, y_px } => {
            format!("Move mouse to ({x_px}, {y_px})")
        }
        StatementKind::MouseClickAt {
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => format!(
            "Click {} at ({x_px}, {y_px}) ({hold_duration_ms} ms)",
            mouse_button.display_label()
        ),
        StatementKind::HoldInputAndClickAt {
            hold_input,
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => format!(
            "Hold {} and click {} at ({x_px}, {y_px}) ({hold_duration_ms} ms)",
            hold_input.display_label(),
            mouse_button.display_label()
        ),
        StatementKind::PlayRecording {
            cached_name,
            speed_multiplier,
            event_count,
            ..
        } => {
            let clip_name = if cached_name.trim().is_empty() {
                "Recording"
            } else {
                cached_name.trim()
            };
            format!("Play recording \"{clip_name}\" ({event_count} events, {speed_multiplier:.2}x)")
        }
        StatementKind::MouseScroll { vertical_steps } => {
            format!("Scroll vertically ({vertical_steps:+})")
        }
        StatementKind::KeyTap {
            key_code,
            hold_duration_ms,
        } => format!("Tap {} ({hold_duration_ms} ms)", key_code.display_label()),
        StatementKind::KeyDown { key_code } => format!("Hold {} down", key_code.display_label()),
        StatementKind::KeyUp { key_code } => format!("Release {}", key_code.display_label()),
        StatementKind::TypeText {
            text,
            keystroke_delay_ms,
            jitter_ms,
        } => {
            let preview_text = truncate_display_text(text, OUTLINE_MAX_TEXT_PREVIEW_CHARS);
            format!("Type \"{preview_text}\" ({keystroke_delay_ms} ms +/- {jitter_ms} ms)")
        }
        StatementKind::WaitFixed { delay_ms } => format!("Wait {delay_ms} ms"),
        StatementKind::WaitRandomUniform {
            min_delay_ms,
            max_delay_ms,
        } => format!("Wait {min_delay_ms}..{max_delay_ms} ms (uniform)"),
        StatementKind::WaitRandomGaussian {
            base_delay_ms,
            min_offset_ms,
            max_offset_ms,
            ..
        } => format!(
            "Wait {base_delay_ms} ms + Gaussian {}..{} ms",
            format_compact_number(*min_offset_ms),
            format_compact_number(*max_offset_ms),
        ),
        StatementKind::SetVariable {
            variable_name,
            value,
        } => format!("Set {variable_name} = {}", format_compact_number(*value)),
        StatementKind::ChangeVariable {
            variable_name,
            delta_value,
        } => format!(
            "Change {variable_name} by {}",
            format_signed_compact_number(*delta_value)
        ),
        StatementKind::RunCustomBlock { cached_name, .. } => format!("Run tile \"{cached_name}\""),
    }
}

fn format_compact_number(number_value: f64) -> String {
    if (number_value.round() - number_value).abs() < 0.05 {
        format!("{:.0}", number_value)
    } else {
        format!("{:.1}", number_value)
    }
}

fn format_signed_compact_number(delta_value: f64) -> String {
    let magnitude_text = format_compact_number(delta_value);
    if delta_value >= 0.0 {
        format!("+{magnitude_text}")
    } else {
        magnitude_text
    }
}

/// Returns the accent color associated with a `BlueprintCategory` badge.
pub(super) fn blueprint_category_badge_palette(
    category: crate::models::BlueprintCategory,
) -> (Color32, Color32, Color32) {
    match category {
        crate::models::BlueprintCategory::Clicking => (
            palette().accent_tint,
            palette().accent_primary,
            palette().accent_primary,
        ),
        crate::models::BlueprintCategory::Gaming => {
            let color = category_color(BlockCategory::Action);
            (palette().surface_panel, color, color)
        }
        crate::models::BlueprintCategory::Typing => {
            let color = category_color(BlockCategory::Timing);
            (palette().surface_panel, color, color)
        }
        crate::models::BlueprintCategory::Utility => (
            palette().surface_panel,
            palette().text_muted,
            palette().border_subtle,
        ),
    }
}
