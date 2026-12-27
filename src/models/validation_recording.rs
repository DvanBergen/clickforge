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
