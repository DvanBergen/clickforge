use clickforge_sdk::{
    KeyCode, MouseButton, RecordedInputAction, RecordedInputEvent, collect_recorded_keys,
    collect_recorded_mouse_buttons, recording_duration_us, validate_recorded_events,
};
use rand::RngExt;
use serde::{Deserialize, Serialize};

use crate::models::blocks::{BlockId, StatementBlock, StatementKind};
use crate::models::script::ScriptDocument;

/// Maximum number of saved 1:1 recorded clips retained in the user's library.
pub const MAX_RECORDED_CLIPS: usize = 64;

/// Maximum display name length in Unicode scalar values for a recorded clip.
pub const MAX_RECORDING_NAME_CHARS: usize = 64;

/// Default maximum merge window (microseconds) when coalescing relative mouse moves into blocks.
pub const MOTION_COALESCE_WINDOW_US: u64 = 16_000;

const MAX_SLUG_CHARS: usize = 24;

/// Options controlling which physical input streams are captured during a recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingCaptureOptions {
    pub record_keyboard: bool,
    pub record_mouse_buttons: bool,
    pub record_mouse_motion: bool,
    pub record_mouse_scroll: bool,
}

impl Default for RecordingCaptureOptions {
    fn default() -> Self {
        Self {
            record_keyboard: true,
            record_mouse_buttons: true,
            record_mouse_motion: true,
            record_mouse_scroll: true,
        }
    }
}

/// Persisted high-fidelity 1:1 mouse and keyboard input clip referenced by `PlayRecording` blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedClip {
    pub id: String,
    pub name: String,
    pub description: String,
    pub events: Vec<RecordedInputEvent>,
    pub updated_at_epoch_ms: u64,
}

impl RecordedClip {
    /// Generates a unique filename-safe identifier from `name`, timestamp, and random hex.
    pub fn generate_unique_id(name: &str) -> String {
        let slug = sanitize_id_slug(name);
        let timestamp_ms = ScriptDocument::current_unix_timestamp_ms();
        let random_suffix: u32 = rand::rng().random();
        format!("rec-{slug}-{timestamp_ms}-{random_suffix:08x}")
    }

    /// Constructs a new validated-ready recorded clip with a freshly generated identifier.
    pub fn from_events(
        name: impl Into<String>,
        description: impl Into<String>,
        events: Vec<RecordedInputEvent>,
    ) -> Self {
        let resolved_name = name.into();
        let updated_at_epoch_ms = ScriptDocument::current_unix_timestamp_ms();
        Self {
            id: Self::generate_unique_id(&resolved_name),
            name: resolved_name,
            description: description.into(),
            events,
            updated_at_epoch_ms,
        }
    }

    /// Returns total recorded clip duration in milliseconds, rounded up to at least 1 ms when non-empty.
    pub fn duration_ms(&self) -> u64 {
        let duration_us = recording_duration_us(&self.events);
        if duration_us == 0 {
            0
        } else {
            duration_us.div_ceil(1_000)
        }
    }

    /// Returns all distinct keyboard keys pressed or released in this clip.
    pub fn collect_emitted_keys(&self) -> Vec<KeyCode> {
        collect_recorded_keys(&self.events)
    }

    /// Returns all distinct mouse buttons pressed or released in this clip.
    pub fn collect_emitted_mouse_buttons(&self) -> Vec<MouseButton> {
        collect_recorded_mouse_buttons(&self.events)
    }

    /// Builds a `StatementKind::PlayRecording` referencing this clip at `1.0x` speed.
    pub fn to_statement_kind(&self) -> StatementKind {
        StatementKind::PlayRecording {
            recording_id: self.id.clone(),
            cached_name: self.name.clone(),
            speed_multiplier: 1.0,
            event_count: u32::try_from(self.events.len()).unwrap_or(u32::MAX),
            duration_ms: self.duration_ms(),
        }
    }
}

/// Looks up a recorded clip by identifier inside `recordings`.
pub fn lookup_recorded_clip<'slice>(
    recordings: &'slice [RecordedClip],
    recording_id: &str,
) -> Option<&'slice RecordedClip> {
    recordings.iter().find(|clip| clip.id == recording_id)
}

/// Validates a recorded clip's name, identifier, and event stream integrity.
pub fn validate_recorded_clip(clip: &RecordedClip) -> Result<(), String> {
    let trimmed_name = clip.name.trim();
    if trimmed_name.is_empty() {
        return Err("Recording name cannot be empty.".to_string());
    }
    if trimmed_name.chars().count() > MAX_RECORDING_NAME_CHARS {
        return Err(format!(
            "Recording name cannot exceed {MAX_RECORDING_NAME_CHARS} characters."
        ));
    }
    validate_recording_id(&clip.id)?;
    if clip.events.is_empty() {
        return Err("Recording contains no captured input events.".to_string());
    }
    validate_recorded_events(&clip.events).map_err(|error| error.to_string())
}

/// Validates that a recording identifier is safe to use as a filename stem.
pub fn validate_recording_id(recording_id: &str) -> Result<(), String> {
    let is_valid = !recording_id.is_empty()
        && recording_id.len() <= 128
        && recording_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if !is_valid {
        return Err(format!(
            "Invalid recording identifier '{recording_id}': must be 1..=128 ASCII alphanumeric, '-' or '_' characters."
        ));
    }
    Ok(())
}

/// Converts raw timestamped events into readable, editable Visual Block statements.
///
/// Adjacent non-overlapping press/release pairs collapse into `MouseClick`/`KeyTap`,
/// consecutive motion samples within `MOTION_COALESCE_WINDOW_US` merge into one
/// `MouseMoveRelative`, and overlapping holds remain explicit `Down`/`Up` blocks.
/// Returns `(blocks, was_truncated)` when `max_blocks` is reached.
pub fn convert_events_to_statements(
    events: &[RecordedInputEvent],
    max_blocks: usize,
    next_block_id: &mut u64,
) -> (Vec<StatementBlock>, bool) {
    let mut output_blocks: Vec<StatementBlock> = Vec::new();
    let mut was_truncated = false;
    let mut last_emitted_us: u64 = 0;
    let mut event_index: usize = 0;

    while event_index < events.len() {
        if output_blocks.len() >= max_blocks {
            was_truncated = true;
            break;
        }
        let current = events[event_index];
        let gap_ms = current.at_us.saturating_sub(last_emitted_us) / 1_000;
        if gap_ms > 0
            && !output_blocks.is_empty()
            && !push_block(
                &mut output_blocks,
                max_blocks,
                next_block_id,
                StatementKind::WaitFixed { delay_ms: gap_ms },
            )
        {
            was_truncated = true;
            break;
        }

        if let Some((paired_kind, consumed_at_us)) = try_pair_tap_or_click(events, event_index) {
            if !push_block(&mut output_blocks, max_blocks, next_block_id, paired_kind) {
                was_truncated = true;
                break;
            }
            last_emitted_us = consumed_at_us;
            event_index = event_index.saturating_add(2);
            continue;
        }

        if let RecordedInputAction::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } = current.action
        {
            let mut sum_x: i64 = i64::from(delta_x_px);
            let mut sum_y: i64 = i64::from(delta_y_px);
            let window_start_us = current.at_us;
            let mut end_us = current.at_us;
            let mut lookahead = event_index.saturating_add(1);
            while lookahead < events.len() {
                let candidate = events[lookahead];
                if candidate.at_us.saturating_sub(window_start_us) > MOTION_COALESCE_WINDOW_US {
                    break;
                }
                let RecordedInputAction::MouseMoveRelative {
                    delta_x_px: next_dx,
                    delta_y_px: next_dy,
                } = candidate.action
                else {
                    break;
                };
                sum_x = sum_x.saturating_add(i64::from(next_dx));
                sum_y = sum_y.saturating_add(i64::from(next_dy));
                end_us = candidate.at_us;
                lookahead = lookahead.saturating_add(1);
            }
            let clamped_dx = sum_x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let clamped_dy = sum_y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            if (clamped_dx != 0 || clamped_dy != 0)
                && !push_block(
                    &mut output_blocks,
                    max_blocks,
                    next_block_id,
                    StatementKind::MouseMoveRelative {
                        delta_x_px: clamped_dx,
                        delta_y_px: clamped_dy,
                    },
                )
            {
                was_truncated = true;
                break;
            }
            last_emitted_us = end_us;
            event_index = lookahead;
            continue;
        }

        let single_kind = action_to_statement_kind(current.action);
        if !push_block(&mut output_blocks, max_blocks, next_block_id, single_kind) {
            was_truncated = true;
            break;
        }
        last_emitted_us = current.at_us;
        event_index = event_index.saturating_add(1);
    }

    (output_blocks, was_truncated)
}

fn try_pair_tap_or_click(
    events: &[RecordedInputEvent],
    start_index: usize,
) -> Option<(StatementKind, u64)> {
    let first = *events.get(start_index)?;
    let second = *events.get(start_index.checked_add(1)?)?;
    let hold_duration_ms = second.at_us.saturating_sub(first.at_us) / 1_000;
    if hold_duration_ms > 60_000 {
        return None;
    }
    match (first.action, second.action) {
        (
            RecordedInputAction::MouseDown { mouse_button: down },
            RecordedInputAction::MouseUp { mouse_button: up },
        ) if down == up => Some((
            StatementKind::MouseClick {
                mouse_button: down,
                hold_duration_ms,
            },
            second.at_us,
        )),
        (
            RecordedInputAction::KeyDown { key_code: down },
            RecordedInputAction::KeyUp { key_code: up },
        ) if down == up => Some((
            StatementKind::KeyTap {
                key_code: down,
                hold_duration_ms,
            },
            second.at_us,
        )),
        _ => None,
    }
}

fn action_to_statement_kind(action: RecordedInputAction) -> StatementKind {
    match action {
        RecordedInputAction::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => StatementKind::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        },
        RecordedInputAction::MouseMoveAbsolute { x_px, y_px } => {
            StatementKind::MouseMoveTo { x_px, y_px }
        }
        RecordedInputAction::MouseDown { mouse_button } => {
            StatementKind::MouseDown { mouse_button }
        }
        RecordedInputAction::MouseUp { mouse_button } => StatementKind::MouseUp { mouse_button },
        RecordedInputAction::MouseScroll { vertical_steps } => {
            StatementKind::MouseScroll { vertical_steps }
        }
        RecordedInputAction::KeyDown { key_code } => StatementKind::KeyDown { key_code },
        RecordedInputAction::KeyUp { key_code } => StatementKind::KeyUp { key_code },
    }
}

fn push_block(
    blocks: &mut Vec<StatementBlock>,
    max_blocks: usize,
    next_block_id: &mut u64,
    kind: StatementKind,
) -> bool {
    if blocks.len() >= max_blocks {
        return false;
    }
    let allocated = (*next_block_id).max(1);
    *next_block_id = allocated.saturating_add(1);
    blocks.push(StatementBlock {
        id: BlockId(allocated),
        kind,
    });
    true
}

fn sanitize_id_slug(raw_name: &str) -> String {
    let mut slug = String::new();
    let mut previous_was_dash = false;
    for character in raw_name.chars() {
        if slug.len() >= MAX_SLUG_CHARS {
            break;
        }
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            previous_was_dash = false;
        } else if !slug.is_empty() && !previous_was_dash {
            slug.push('-');
            previous_was_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "clip".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_recorded_events_to_paired_clicks_coalesced_motion_and_overlapping_holds() {
        let events = vec![
            RecordedInputEvent {
                at_us: 0,
                action: RecordedInputAction::MouseMoveRelative {
                    delta_x_px: 10,
                    delta_y_px: -5,
                },
            },
            RecordedInputEvent {
                at_us: 4_000,
                action: RecordedInputAction::MouseMoveRelative {
                    delta_x_px: 15,
                    delta_y_px: 5,
                },
            },
            RecordedInputEvent {
                at_us: 50_000,
                action: RecordedInputAction::KeyDown {
                    key_code: KeyCode::LeftShift,
                },
            },
            RecordedInputEvent {
                at_us: 65_000,
                action: RecordedInputAction::MouseDown {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 80_000,
                action: RecordedInputAction::MouseUp {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 95_000,
                action: RecordedInputAction::KeyUp {
                    key_code: KeyCode::LeftShift,
                },
            },
        ];

        let mut next_id = 1_u64;
        let (blocks, truncated) = convert_events_to_statements(&events, 50, &mut next_id);
        assert!(!truncated);
        assert_eq!(
            blocks[0].kind,
            StatementKind::MouseMoveRelative {
                delta_x_px: 25,
                delta_y_px: 0
            }
        );
        assert_eq!(blocks[1].kind, StatementKind::WaitFixed { delay_ms: 46 });
        assert_eq!(
            blocks[2].kind,
            StatementKind::KeyDown {
                key_code: KeyCode::LeftShift
            }
        );
        assert_eq!(blocks[3].kind, StatementKind::WaitFixed { delay_ms: 15 });
        assert_eq!(
            blocks[4].kind,
            StatementKind::MouseClick {
                mouse_button: MouseButton::Left,
                hold_duration_ms: 15
            }
        );
        assert_eq!(blocks[5].kind, StatementKind::WaitFixed { delay_ms: 15 });
        assert_eq!(
            blocks[6].kind,
            StatementKind::KeyUp {
                key_code: KeyCode::LeftShift
            }
        );
    }
}
