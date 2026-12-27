use clickforge_sdk::KeyCode;

use crate::models::blocks::BlockId;
use crate::models::custom_blocks::{
    CustomBlockDefinition, MAX_CUSTOM_BLOCK_CALL_DEPTH, lookup_custom_block,
};
use crate::models::recording::RecordedClip;
use crate::models::validation::{
    ValidationIssueCode, ValidationReport, validate_statement_slice_with_options,
};

struct CustomTileValidationWalk<'library, 'report> {
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    custom_blocks: &'library [CustomBlockDefinition],
    recordings: &'library [RecordedClip],
    active_call_stack: Vec<&'library str>,
    checked_tile_ids: Vec<&'library str>,
    report: &'report mut ValidationReport,
}

impl<'library> CustomTileValidationWalk<'library, '_> {
    fn validate_tile_tree(&mut self, definition: &'library CustomBlockDefinition) {
        if !self.checked_tile_ids.contains(&definition.id.as_str()) {
            self.checked_tile_ids.push(definition.id.as_str());
            self.validate_single_tile_safety(definition);
        }

        for nested_id in definition.referenced_custom_block_ids() {
            if self.active_call_stack.contains(&nested_id.as_str()) {
                self.report.push_issue(
                    ValidationIssueCode::CyclicCustomBlock,
                    self.calling_block_id,
                    format!(
                        "Custom tile '{}' contains cyclic recursion involving '{nested_id}'.",
                        definition.name
                    ),
                );
                continue;
            }
            if self.active_call_stack.len() >= MAX_CUSTOM_BLOCK_CALL_DEPTH {
                self.report.push_issue(
                    ValidationIssueCode::CyclicCustomBlock,
                    self.calling_block_id,
                    format!(
                        "Custom tile '{}' exceeds maximum nesting depth of {MAX_CUSTOM_BLOCK_CALL_DEPTH}.",
                        definition.name
                    ),
                );
                continue;
            }
            let Some(nested_definition) = lookup_custom_block(self.custom_blocks, &nested_id)
            else {
                self.report.push_issue(
                    ValidationIssueCode::MissingCustomBlock,
                    self.calling_block_id,
                    format!(
                        "Custom tile '{}' references missing custom tile '{nested_id}'.",
                        definition.name
                    ),
                );
                continue;
            };
            self.active_call_stack.push(nested_definition.id.as_str());
            self.validate_tile_tree(nested_definition);
            self.active_call_stack.pop();
        }
    }

    fn validate_single_tile_safety(&mut self, definition: &CustomBlockDefinition) {
        validate_statement_slice_with_options(
            &definition.statements,
            self.calling_block_id,
            Some((self.kill_switch_key, None, self.recordings)),
            self.report,
        );
        let Some(kill_key) = self.kill_switch_key else {
            return;
        };
        if definition.collect_emitted_keys().contains(&kill_key) {
            self.report.push_issue(
                ValidationIssueCode::KillSwitchCollision,
                self.calling_block_id,
                format!(
                    "Hard Kill-Switch key ({}) collides with a key emitted inside custom tile '{}'.",
                    kill_key.display_label(),
                    definition.name
                ),
            );
        }
        if definition.collect_condition_keys().contains(&kill_key) {
            self.report.push_issue(
                ValidationIssueCode::KillSwitchCollision,
                self.calling_block_id,
                format!(
                    "Hard Kill-Switch key ({}) collides with an input checked inside custom tile '{}'.",
                    kill_key.display_label(),
                    definition.name
                ),
            );
        }
    }
}

pub(crate) fn validate_custom_block_call(
    custom_block_id: &str,
    cached_name: &str,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    custom_blocks: &[CustomBlockDefinition],
    recordings: &[RecordedClip],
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
    active_call_stack.push(root_definition.id.as_str());
    let mut walk = CustomTileValidationWalk {
        calling_block_id,
        kill_switch_key,
        custom_blocks,
        recordings,
        active_call_stack,
        checked_tile_ids: Vec::new(),
        report,
    };
    walk.validate_tile_tree(root_definition);
}
