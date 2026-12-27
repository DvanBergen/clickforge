use clickforge_sdk::{KeyCode, validate_playback_speed, validate_screen_coords};

use crate::models::blocks::BlockId;
use crate::models::recording::{RecordedClip, lookup_recorded_clip, validate_recorded_clip};
use crate::models::validation::{MAX_HOLD_DURATION_MS, ValidationIssueCode, ValidationReport};

pub(crate) fn validate_position_statement(
    x_px: i32,
    y_px: i32,
    hold_duration_ms: Option<u64>,
    block_id: Option<BlockId>,
    report: &mut ValidationReport,
) {
    if let Err(coord_error) = validate_screen_coords(x_px, y_px) {
        report.push_issue(
            ValidationIssueCode::InvalidScreenPosition,
            block_id,
            coord_error.to_string(),
        );
    }
    if let Some(hold_ms) = hold_duration_ms
        && hold_ms > MAX_HOLD_DURATION_MS
    {
        report.push_issue(
            ValidationIssueCode::InvalidTimingRange,
            block_id,
            format!("Hold duration {hold_ms} ms exceeds limit of {MAX_HOLD_DURATION_MS} ms."),
        );
    }
}

pub(crate) fn validate_play_recording_block(
    recording_id: &str,
    cached_name: &str,
    speed_multiplier: f64,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    recordings: &[RecordedClip],
    report: &mut ValidationReport,
) {
    if let Err(speed_error) = validate_playback_speed(speed_multiplier) {
        report.push_issue(
            ValidationIssueCode::InvalidPlaybackSpeed,
            calling_block_id,
            speed_error.to_string(),
        );
    }
    let Some(clip) = lookup_recorded_clip(recordings, recording_id) else {
        let label = if cached_name.trim().is_empty() {
            recording_id
        } else {
            cached_name
        };
        report.push_issue(
            ValidationIssueCode::MissingRecording,
            calling_block_id,
            format!("Recording clip '{label}' ({recording_id}) was not found."),
        );
        return;
    };
    if let Err(clip_error) = validate_recorded_clip(clip) {
        report.push_issue(
            ValidationIssueCode::InvalidRecording,
            calling_block_id,
            format!("Recording clip '{}' is invalid: {clip_error}", clip.name),
        );
        return;
    }
    if let Some(kill_key) = kill_switch_key
        && clip.collect_emitted_keys().contains(&kill_key)
    {
        report.push_issue(
            ValidationIssueCode::KillSwitchCollision,
            calling_block_id,
            format!(
                "Hard Kill-Switch key ({}) collides with a key emitted inside recording '{}'.",
                kill_key.display_label(),
                clip.name
            ),
        );
    }
}

pub(crate) fn validate_custom_block_call(
    custom_block_id: &str,
    cached_name: &str,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    custom_blocks: &[crate::models::custom_blocks::CustomBlockDefinition],
    recordings: &[RecordedClip],
    report: &mut ValidationReport,
) {
    use crate::models::custom_blocks::{MAX_CUSTOM_BLOCK_CALL_DEPTH, lookup_custom_block};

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
        recordings,
        &mut active_call_stack,
        &mut checked_tile_ids,
        report,
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_resolved_custom_block_tree<'library>(
    definition: &'library crate::models::custom_blocks::CustomBlockDefinition,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    custom_blocks: &'library [crate::models::custom_blocks::CustomBlockDefinition],
    recordings: &'library [RecordedClip],
    active_call_stack: &mut Vec<&'library str>,
    checked_tile_ids: &mut Vec<&'library str>,
    report: &mut ValidationReport,
) {
    use crate::models::custom_blocks::{MAX_CUSTOM_BLOCK_CALL_DEPTH, lookup_custom_block};

    if !checked_tile_ids.contains(&definition.id.as_str()) {
        checked_tile_ids.push(definition.id.as_str());
        validate_custom_tile_safety(
            definition,
            calling_block_id,
            kill_switch_key,
            recordings,
            report,
        );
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
            recordings,
            active_call_stack,
            checked_tile_ids,
            report,
        );
        active_call_stack.pop();
    }
}

fn validate_custom_tile_safety(
    definition: &crate::models::custom_blocks::CustomBlockDefinition,
    calling_block_id: Option<BlockId>,
    kill_switch_key: Option<KeyCode>,
    recordings: &[RecordedClip],
    report: &mut ValidationReport,
) {
    crate::models::validation::validate_statement_slice_with_options(
        &definition.statements,
        calling_block_id,
        Some((kill_switch_key, None, recordings)),
        report,
    );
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
