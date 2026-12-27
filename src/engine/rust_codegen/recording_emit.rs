use clickforge_sdk::{InputTrigger, RecordedInputAction, RecordedInputEvent};

use crate::models::{RecordedClip, lookup_recorded_clip};

pub(super) fn emit_hold_input_and_click_at(
    prefix: &str,
    hold_input: InputTrigger,
    mouse_button: clickforge_sdk::MouseButton,
    x_px: i32,
    y_px: i32,
    hold_duration_ms: u64,
    output_lines: &mut Vec<String>,
) {
    let trigger_expr = match hold_input {
        InputTrigger::Mouse(button) => format!("InputTrigger::Mouse(MouseButton::{button:?})"),
        InputTrigger::Key(key) => format!("InputTrigger::Key(KeyCode::{key:?})"),
    };
    output_lines.push(format!(
        "{prefix}script_context.hold_input_and_click_at({trigger_expr}, MouseButton::{mouse_button:?}, {x_px}, {y_px}, {hold_duration_ms})?;"
    ));
}

pub(super) fn emit_play_recording(
    prefix: &str,
    recording_id: &str,
    cached_name: &str,
    speed_multiplier: f64,
    recordings: &[RecordedClip],
    output_lines: &mut Vec<String>,
) {
    let Some(clip) = lookup_recorded_clip(recordings, recording_id) else {
        output_lines.push(format!(
            "{prefix}// Missing recording clip: {} ({})",
            sanitize_comment(cached_name),
            sanitize_comment(recording_id)
        ));
        return;
    };
    let speed_lit = format_speed_literal(speed_multiplier);
    output_lines.push(format!(
        "{prefix}// Recording: {} ({} events)",
        sanitize_comment(&clip.name),
        clip.events.len()
    ));
    output_lines.push(format!("{prefix}let recorded_events = ["));
    for event in &clip.events {
        output_lines.push(format!("{prefix}    {},", format_recorded_event(event)));
    }
    output_lines.push(format!("{prefix}];"));
    output_lines.push(format!(
        "{prefix}script_context.play_recorded_events(&recorded_events, {speed_lit})?;"
    ));
}

fn format_recorded_event(event: &RecordedInputEvent) -> String {
    let action_expr = match event.action {
        RecordedInputAction::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => format!(
            "RecordedInputAction::MouseMoveRelative {{ delta_x_px: {delta_x_px}, delta_y_px: {delta_y_px} }}"
        ),
        RecordedInputAction::MouseMoveAbsolute { x_px, y_px } => {
            format!("RecordedInputAction::MouseMoveAbsolute {{ x_px: {x_px}, y_px: {y_px} }}")
        }
        RecordedInputAction::MouseDown { mouse_button } => {
            format!(
                "RecordedInputAction::MouseDown {{ mouse_button: MouseButton::{mouse_button:?} }}"
            )
        }
        RecordedInputAction::MouseUp { mouse_button } => {
            format!(
                "RecordedInputAction::MouseUp {{ mouse_button: MouseButton::{mouse_button:?} }}"
            )
        }
        RecordedInputAction::MouseScroll { vertical_steps } => {
            format!("RecordedInputAction::MouseScroll {{ vertical_steps: {vertical_steps} }}")
        }
        RecordedInputAction::KeyDown { key_code } => {
            format!("RecordedInputAction::KeyDown {{ key_code: KeyCode::{key_code:?} }}")
        }
        RecordedInputAction::KeyUp { key_code } => {
            format!("RecordedInputAction::KeyUp {{ key_code: KeyCode::{key_code:?} }}")
        }
    };
    format!(
        "RecordedInputEvent {{ at_us: {}_u64, action: {action_expr} }}",
        event.at_us
    )
}

fn format_speed_literal(speed_multiplier: f64) -> String {
    let clamped = if speed_multiplier.is_finite() {
        speed_multiplier.clamp(0.1, 10.0)
    } else {
        1.0
    };
    let text = format!("{clamped:?}");
    if text.contains('.') || text.contains('e') || text.contains('E') {
        format!("{text}_f64")
    } else {
        format!("{text}.0_f64")
    }
}

fn sanitize_comment(raw: &str) -> String {
    raw.chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect()
}
