use std::collections::HashMap;

use rand::RngExt;

use crate::models::{ConditionExpr, PhysicalInputReader};

/// Maximum distinct local script variables permitted per Visual Block execution.
pub const MAX_SCRIPT_VARIABLES: usize = 64;

pub(super) fn set_variable_value(
    variables: &mut HashMap<String, f64>,
    variable_name: &str,
    value: f64,
) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!(
            "variable '{variable_name}' received a non-finite value"
        ));
    }
    ensure_variable_capacity(variables, variable_name)?;
    variables.insert(variable_name.to_string(), value);
    Ok(())
}

pub(super) fn change_variable_value(
    variables: &mut HashMap<String, f64>,
    variable_name: &str,
    delta_value: f64,
) -> Result<(), String> {
    if !delta_value.is_finite() {
        return Err(format!(
            "variable '{variable_name}' delta must be a finite number"
        ));
    }
    ensure_variable_capacity(variables, variable_name)?;
    let current_value = variables.get(variable_name).copied().unwrap_or(0.0);
    let updated_value = current_value + delta_value;
    if !updated_value.is_finite() {
        return Err(format!(
            "variable '{variable_name}' overflowed to a non-finite value"
        ));
    }
    variables.insert(variable_name.to_string(), updated_value);
    Ok(())
}

fn ensure_variable_capacity(
    variables: &HashMap<String, f64>,
    variable_name: &str,
) -> Result<(), String> {
    if variables.contains_key(variable_name) {
        return Ok(());
    }
    if variables.len() >= MAX_SCRIPT_VARIABLES {
        return Err(format!(
            "script variable limit of {MAX_SCRIPT_VARIABLES} exceeded"
        ));
    }
    Ok(())
}

pub(super) fn evaluate_condition_expr(
    condition: &ConditionExpr,
    physical_input: &dyn PhysicalInputReader,
    variables: &HashMap<String, f64>,
) -> bool {
    match condition {
        ConditionExpr::IsInputPressed { input } => physical_input.is_trigger_pressed(*input),
        ConditionExpr::RandomChance { chance_percent } => {
            if !chance_percent.is_finite() || *chance_percent <= 0.0 {
                return false;
            }
            if *chance_percent >= 100.0 {
                return true;
            }
            let rolled_percent: f64 = rand::rng().random_range(0.0_f64..100.0_f64);
            rolled_percent < *chance_percent
        }
        ConditionExpr::CompareVariable {
            variable_name,
            operator,
            target_value,
        } => {
            let current_value = variables.get(variable_name).copied().unwrap_or(0.0);
            operator.evaluate(current_value, *target_value)
        }
        ConditionExpr::Not { inner_condition } => {
            !evaluate_condition_expr(inner_condition, physical_input, variables)
        }
        ConditionExpr::And {
            left_condition,
            right_condition,
        } => {
            evaluate_condition_expr(left_condition, physical_input, variables)
                && evaluate_condition_expr(right_condition, physical_input, variables)
        }
        ConditionExpr::Or {
            left_condition,
            right_condition,
        } => {
            evaluate_condition_expr(left_condition, physical_input, variables)
                || evaluate_condition_expr(right_condition, physical_input, variables)
        }
    }
}
