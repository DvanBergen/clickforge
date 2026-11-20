use clickforge_sdk::InputTrigger;

use crate::models::{ComparisonOperator, ConditionExpr};

const INDENT_WIDTH_SPACES: usize = 4;

pub(super) fn emit_gaussian_wait_lines(
    base_delay_ms: u64,
    min_offset_ms: f64,
    max_offset_ms: f64,
    mean_offset_ms: f64,
    std_dev_ms: f64,
    prefix: &str,
    output_lines: &mut Vec<String>,
) {
    let min_literal = format_f64_literal(min_offset_ms);
    let max_literal = format_f64_literal(max_offset_ms);
    let mean_literal = format_f64_literal(mean_offset_ms);
    let std_dev_literal = format_f64_literal(std_dev_ms);
    output_lines.push(format!(
        "{prefix}let gaussian_range_ms = GaussianRangeMs::new({min_literal}, {max_literal}, {mean_literal}, {std_dev_literal})?;"
    ));
    if base_delay_ms == 0 {
        output_lines.push(format!(
            "{prefix}script_context.wait_gaussian_ms(gaussian_range_ms)?;"
        ));
    } else {
        output_lines.push(format!(
            "{prefix}script_context.wait_base_plus_gaussian_ms({base_delay_ms}, gaussian_range_ms)?;"
        ));
    }
}

pub(super) fn format_chord_pressed_expr(
    trigger_input: InputTrigger,
    additional_held_inputs: &[InputTrigger],
) -> String {
    let mut expressions = Vec::with_capacity(1_usize.saturating_add(additional_held_inputs.len()));
    expressions.push(format_input_pressed_expr(trigger_input));
    for required_input in additional_held_inputs {
        expressions.push(format_input_pressed_expr(*required_input));
    }
    expressions.join(" && ")
}

pub(super) fn format_input_pressed_expr(trigger: InputTrigger) -> String {
    match trigger {
        InputTrigger::Mouse(mouse_button) => {
            format!("script_context.is_mouse_pressed(MouseButton::{mouse_button:?})?")
        }
        InputTrigger::Key(key_code) => {
            format!("script_context.is_key_pressed(KeyCode::{key_code:?})?")
        }
    }
}

pub(super) fn format_condition_expr(condition: &ConditionExpr) -> String {
    match condition {
        ConditionExpr::IsInputPressed { input } => format_input_pressed_expr(*input),
        ConditionExpr::RandomChance { chance_percent } => {
            let clamped_percent = if chance_percent.is_finite() {
                chance_percent.clamp(0.0, 100.0)
            } else {
                0.0
            };
            format!(
                "(rand::rng().random_range(0.0_f64..100.0_f64) < {})",
                format_f64_literal(clamped_percent)
            )
        }
        ConditionExpr::CompareVariable {
            variable_name,
            operator,
            target_value,
        } => {
            let read_expr =
                format!("script_variables.get({variable_name:?}).copied().unwrap_or(0.0_f64)");
            let target_literal = format_f64_literal(*target_value);
            match operator {
                ComparisonOperator::Equal => {
                    format!("(({read_expr} - {target_literal}).abs() <= 1e-9_f64)")
                }
                ComparisonOperator::NotEqual => {
                    format!("(({read_expr} - {target_literal}).abs() > 1e-9_f64)")
                }
                ComparisonOperator::LessThan => format!("({read_expr} < {target_literal})"),
                ComparisonOperator::LessOrEqual => format!("({read_expr} <= {target_literal})"),
                ComparisonOperator::GreaterThan => format!("({read_expr} > {target_literal})"),
                ComparisonOperator::GreaterOrEqual => format!("({read_expr} >= {target_literal})"),
            }
        }
        ConditionExpr::Not { inner_condition } => {
            format!("!({})", format_condition_expr(inner_condition))
        }
        ConditionExpr::And {
            left_condition,
            right_condition,
        } => format!(
            "({}) && ({})",
            format_condition_expr(left_condition),
            format_condition_expr(right_condition)
        ),
        ConditionExpr::Or {
            left_condition,
            right_condition,
        } => format!(
            "({}) || ({})",
            format_condition_expr(left_condition),
            format_condition_expr(right_condition)
        ),
    }
}

pub(super) fn indent_prefix(indent_level: usize) -> String {
    " ".repeat(indent_level.saturating_mul(INDENT_WIDTH_SPACES))
}

pub(super) fn format_f64_literal(numeric_value: f64) -> String {
    let finite_value = if numeric_value.is_finite() {
        numeric_value
    } else {
        0.0
    };
    let formatted = format!("{finite_value:?}");
    if formatted.contains('.') || formatted.contains('e') || formatted.contains('E') {
        format!("{formatted}_f64")
    } else {
        format!("{formatted}.0_f64")
    }
}

pub(super) fn sanitize_single_line_comment(raw_text: &str) -> String {
    raw_text
        .chars()
        .map(|character| {
            if character == '\n' || character == '\r' {
                ' '
            } else {
                character
            }
        })
        .collect()
}
