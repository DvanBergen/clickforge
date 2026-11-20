use clickforge_sdk::KeyCode;

use crate::models::blocks::BlockId;
use crate::models::custom_blocks::{
    CustomBlockDefinition, MAX_CUSTOM_BLOCK_CALL_DEPTH, lookup_custom_block,
};
use crate::models::validation::{
    ValidationIssueCode, ValidationReport, validate_statement_slice_with_options,
};

pub(crate) fn validate_custom_block_call(
    custom_block_id: &str,
    cached_name: &str,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    custom_blocks: &[CustomBlockDefinition],
    report: &mut ValidationReport,
) {
    let Some(root_definition) = lookup_custom_block(custom_blocks, custom_block_id) else {
        let display_label = if cached_name.trim().is_empty() {
            custom_block_id
        } else {
            cached_name
        };
        report.push_issue(
            ValidationIssueCode::MissingCustomBlock,
            calling_block_id,
            format!("Custom tile '{display_label}' ({custom_block_id}) was not found."),
        );
        return;
    };

    let mut active_call_stack: Vec<&str> = Vec::with_capacity(MAX_CUSTOM_BLOCK_CALL_DEPTH);
    let mut checked_tile_ids: Vec<&str> = Vec::new();
    active_call_stack.push(root_definition.id.as_str());
    validate_resolved_custom_block_tree(
        root_definition,
        calling_block_id,
        kill_switch_key,
        custom_blocks,
        &mut active_call_stack,
        &mut checked_tile_ids,
        report,
    );
}

fn validate_resolved_custom_block_tree<'library>(
    definition: &'library CustomBlockDefinition,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    custom_blocks: &'library [CustomBlockDefinition],
    active_call_stack: &mut Vec<&'library str>,
    checked_tile_ids: &mut Vec<&'library str>,
    report: &mut ValidationReport,
) {
    if !checked_tile_ids.contains(&definition.id.as_str()) {
        checked_tile_ids.push(definition.id.as_str());
        validate_custom_tile_safety(definition, calling_block_id, kill_switch_key, report);
    }

    for nested_id in definition.referenced_custom_block_ids() {
        if active_call_stack.contains(&nested_id.as_str()) {
            report.push_issue(
                ValidationIssueCode::CyclicCustomBlock,
                calling_block_id,
                format!(
                    "Custom tile '{}' contains cyclic recursion involving '{nested_id}'.",
                    definition.name
                ),
            );
            continue;
        }
        if active_call_stack.len() >= MAX_CUSTOM_BLOCK_CALL_DEPTH {
            report.push_issue(
                ValidationIssueCode::CyclicCustomBlock,
                calling_block_id,
                format!(
                    "Custom tile '{}' exceeds maximum nesting depth of {MAX_CUSTOM_BLOCK_CALL_DEPTH}.",
                    definition.name
                ),
            );
            continue;
        }
        let Some(nested_definition) = lookup_custom_block(custom_blocks, &nested_id) else {
            report.push_issue(
                ValidationIssueCode::MissingCustomBlock,
                calling_block_id,
                format!(
                    "Custom tile '{}' references missing custom tile '{nested_id}'.",
                    definition.name
                ),
            );
            continue;
        };
        active_call_stack.push(nested_definition.id.as_str());
        validate_resolved_custom_block_tree(
            nested_definition,
            calling_block_id,
            kill_switch_key,
            custom_blocks,
            active_call_stack,
            checked_tile_ids,
            report,
        );
        active_call_stack.pop();
    }
}

fn validate_custom_tile_safety(
    definition: &CustomBlockDefinition,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    report: &mut ValidationReport,
) {
    validate_statement_slice_with_options(&definition.statements, calling_block_id, None, report);
    let Some(kill_key) = kill_switch_key else {
        return;
    };
    if definition.collect_emitted_keys().contains(&kill_key) {
        report.push_issue(
            ValidationIssueCode::KillSwitchCollision,
            calling_block_id,
            format!(
                "Hard Kill-Switch key ({}) collides with a key emitted inside custom tile '{}'.",
                kill_key.display_label(),
                definition.name
            ),
        );
    }
    if definition.collect_condition_keys().contains(&kill_key) {
        report.push_issue(
            ValidationIssueCode::KillSwitchCollision,
            calling_block_id,
            format!(
                "Hard Kill-Switch key ({}) collides with an input checked inside custom tile '{}'.",
                kill_key.display_label(),
                definition.name
            ),
        );
    }
}
