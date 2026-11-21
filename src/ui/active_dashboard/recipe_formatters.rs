//! Compact label formatters for keys, trigger chords, conditions, durations, and numeric values.

use clickforge_sdk::{InputTrigger, KeyCode};

use crate::models::{ConditionExpr, TriggerBlock};
use crate::ui::glyphs::GlyphKind;

const MAX_CONDITION_PREVIEW_DEPTH: usize = 3;
const MS_PER_SECOND: u64 = 1_000;
const WHOLE_NUMBER_EPSILON: f64 = 0.05;

const COMPACT_KEY_ALIASES: &[(KeyCode, &str)] = &[
    (KeyCode::LeftShift, "Shift"),
    (KeyCode::RightShift, "RShift"),
    (KeyCode::LeftCtrl, "Ctrl"),
    (KeyCode::RightCtrl, "RCtrl"),
    (KeyCode::LeftAlt, "Alt"),
    (KeyCode::RightAlt, "RAlt"),
    (KeyCode::LeftSuper, "Super"),
    (KeyCode::RightSuper, "RSuper"),
    (KeyCode::CapsLock, "Caps"),
    (KeyCode::Up, "Up"),
    (KeyCode::Down, "Down"),
    (KeyCode::Left, "Left"),
    (KeyCode::Right, "Right"),
    (KeyCode::Escape, "Esc"),
    (KeyCode::Backspace, "Bksp"),
    (KeyCode::Delete, "Del"),
    (KeyCode::PageUp, "PgUp"),
    (KeyCode::PageDown, "PgDn"),
    (KeyCode::PrintScreen, "PrtSc"),
    (KeyCode::ScrollLock, "ScrLk"),
];

pub(super) fn format_compact_trigger_chord(trigger: &TriggerBlock) -> String {
    let trigger_inputs = trigger.all_trigger_inputs();
    if trigger_inputs.is_empty() {
        return "Active".to_string();
    }
    trigger_inputs
        .into_iter()
        .map(format_compact_input)
        .collect::<Vec<_>>()
        .join(" + ")
}

pub(super) fn format_compact_input(input: InputTrigger) -> &'static str {
    match input {
        InputTrigger::Mouse(mouse_button) => mouse_button.short_label(),
        InputTrigger::Key(key_code) => format_compact_key(key_code),
    }
}

pub(super) fn format_compact_key(key_code: KeyCode) -> &'static str {
    for &(candidate_key, short_name) in COMPACT_KEY_ALIASES {
        if candidate_key == key_code {
            return short_name;
        }
    }
    key_code.display_label()
}

pub(super) fn format_condition(condition: &ConditionExpr, depth: usize) -> String {
    if depth >= MAX_CONDITION_PREVIEW_DEPTH {
        return "...".to_string();
    }
    let next_depth = depth.saturating_add(1);
    match condition {
        ConditionExpr::IsInputPressed { input } => format_compact_input(*input).to_string(),
        ConditionExpr::RandomChance { chance_percent } => {
            format!("{}%", format_float(*chance_percent))
        }
        ConditionExpr::CompareVariable {
            variable_name,
            operator,
            target_value,
        } => format!(
            "{variable_name}{}{}",
            operator.display_symbol(),
            format_float(*target_value)
        ),
        ConditionExpr::Not { inner_condition } => {
            format!("!{}", format_condition(inner_condition, next_depth))
        }
        ConditionExpr::And {
            left_condition,
            right_condition,
        } => format!(
            "{} & {}",
            format_condition(left_condition, next_depth),
            format_condition(right_condition, next_depth)
        ),
        ConditionExpr::Or {
            left_condition,
            right_condition,
        } => format!(
            "{} | {}",
            format_condition(left_condition, next_depth),
            format_condition(right_condition, next_depth)
        ),
    }
}

pub(super) fn format_duration(delay_ms: u64) -> String {
    if delay_ms >= MS_PER_SECOND && delay_ms.is_multiple_of(MS_PER_SECOND) {
        format!("{} s", delay_ms / MS_PER_SECOND)
    } else {
        format!("{delay_ms} ms")
    }
}

pub(super) fn format_uniform_wait(min_delay_ms: u64, max_delay_ms: u64) -> String {
    let are_whole_seconds = min_delay_ms >= MS_PER_SECOND
        && max_delay_ms >= MS_PER_SECOND
        && min_delay_ms.is_multiple_of(MS_PER_SECOND)
        && max_delay_ms.is_multiple_of(MS_PER_SECOND);
    if are_whole_seconds {
        format!(
            "Wait {}..{} s",
            min_delay_ms / MS_PER_SECOND,
            max_delay_ms / MS_PER_SECOND
        )
    } else {
        format!("Wait {min_delay_ms}..{max_delay_ms} ms")
    }
}

pub(super) fn describe_gaussian_wait(
    base_delay_ms: u64,
    min_offset_ms: f64,
    max_offset_ms: f64,
    mean_offset_ms: f64,
    std_dev_ms: f64,
) -> (GlyphKind, String, String) {
    let min_text = format_float(min_offset_ms);
    let max_text = format_float(max_offset_ms);
    let mean_text = format_float(mean_offset_ms);
    let std_text = format_float(std_dev_ms);
    let label = if base_delay_ms > 0 {
        format!("{base_delay_ms} + G({min_text}..{max_text}) ms")
    } else {
        format!("G({min_text}..{max_text}) ms")
    };
    let tooltip = format!(
        "Wait {base_delay_ms} ms + Gaussian {min_text}..{max_text} ms (mean {mean_text}, std {std_text})"
    );
    (GlyphKind::GaussianWave, label, tooltip)
}

pub(super) fn format_float(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded_value = value.round();
    if (value - rounded_value).abs() < WHOLE_NUMBER_EPSILON {
        format!("{}", rounded_value as i64)
    } else {
        format!("{value:.1}")
    }
}
