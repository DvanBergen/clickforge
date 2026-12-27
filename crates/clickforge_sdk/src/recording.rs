use serde::{Deserialize, Serialize};

use crate::input_types::{KeyCode, MouseButton};
use crate::{ScriptError, ScriptResult};

/// Minimum allowed absolute screen coordinate in logical pixels (supports multi-monitor offsets).
pub const MIN_SCREEN_COORD_PX: i32 = -32_768;

/// Maximum allowed absolute screen coordinate in logical pixels.
pub const MAX_SCREEN_COORD_PX: i32 = 32_768;

/// Maximum number of recorded events permitted inside a single 1:1 input recording.
pub const MAX_RECORDED_EVENTS: usize = 50_000;

/// Maximum permitted duration for a single input recording in microseconds (5 minutes).
pub const MAX_RECORDING_DURATION_US: u64 = 300_000_000;

/// Minimum allowed playback speed multiplier for recorded sequences.
pub const MIN_PLAYBACK_SPEED: f64 = 0.1;

/// Maximum allowed playback speed multiplier for recorded sequences.
pub const MAX_PLAYBACK_SPEED: f64 = 10.0;

/// Default settle delay after pressing a modifier input before moving/clicking in `hold_input_and_click_at`.
pub const HOLD_MODIFIER_SETTLE_MS: u64 = 15;

/// Default settle delay after warping the pointer to an absolute position before pressing a button.
pub const POINTER_WARP_SETTLE_MS: u64 = 8;

/// Single atomic input action captured inside a 1:1 mouse/keyboard recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedInputAction {
    MouseMoveRelative { delta_x_px: i32, delta_y_px: i32 },
    MouseMoveAbsolute { x_px: i32, y_px: i32 },
    MouseDown { mouse_button: MouseButton },
    MouseUp { mouse_button: MouseButton },
    MouseScroll { vertical_steps: i32 },
    KeyDown { key_code: KeyCode },
    KeyUp { key_code: KeyCode },
}

/// Timestamped input event stored in a lossless ClickForge recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RecordedInputEvent {
    /// Monotonic offset from the start of the recording in microseconds.
    pub at_us: u64,
    pub action: RecordedInputAction,
}

/// Validates that absolute screen coordinates are within safe logical pixel bounds.
pub fn validate_screen_coords(x_px: i32, y_px: i32) -> ScriptResult<()> {
    if !(MIN_SCREEN_COORD_PX..=MAX_SCREEN_COORD_PX).contains(&x_px)
        || !(MIN_SCREEN_COORD_PX..=MAX_SCREEN_COORD_PX).contains(&y_px)
    {
        return Err(ScriptError::InvalidArgument {
            reason: format!(
                "screen position ({x_px}, {y_px}) falls outside [{MIN_SCREEN_COORD_PX}..={MAX_SCREEN_COORD_PX}]"
            ),
        });
    }
    Ok(())
}

/// Validates playback speed multiplier is finite and within `[MIN_PLAYBACK_SPEED, MAX_PLAYBACK_SPEED]`.
pub fn validate_playback_speed(speed_multiplier: f64) -> ScriptResult<()> {
    if !speed_multiplier.is_finite()
        || !(MIN_PLAYBACK_SPEED..=MAX_PLAYBACK_SPEED).contains(&speed_multiplier)
    {
        return Err(ScriptError::InvalidArgument {
            reason: format!(
                "playback speed ({speed_multiplier}) must fall within [{MIN_PLAYBACK_SPEED}..={MAX_PLAYBACK_SPEED}]"
            ),
        });
    }
    Ok(())
}

/// Validates event count, monotonic timestamps, screen coordinate bounds, and duration limits.
pub fn validate_recorded_events(events: &[RecordedInputEvent]) -> ScriptResult<()> {
    if events.len() > MAX_RECORDED_EVENTS {
        return Err(ScriptError::InvalidArgument {
            reason: format!(
                "recorded event count {} exceeds limit of {MAX_RECORDED_EVENTS}",
                events.len()
            ),
        });
    }
    let mut previous_us: u64 = 0;
    for (index, event) in events.iter().enumerate() {
        if event.at_us > MAX_RECORDING_DURATION_US {
            return Err(ScriptError::InvalidArgument {
                reason: format!(
                    "event {index} timestamp {} us exceeds max duration {} us",
                    event.at_us, MAX_RECORDING_DURATION_US
                ),
            });
        }
        if index > 0 && event.at_us < previous_us {
            return Err(ScriptError::InvalidArgument {
                reason: format!(
                    "recorded events must be monotonically ordered (event {index}: {} us < {} us)",
                    event.at_us, previous_us
                ),
            });
        }
        previous_us = event.at_us;
        if let RecordedInputAction::MouseMoveAbsolute { x_px, y_px } = event.action {
            validate_screen_coords(x_px, y_px)?;
        }
    }
    Ok(())
}

/// Collects every distinct keyboard key referenced by a recorded event slice.
pub fn collect_recorded_keys(events: &[RecordedInputEvent]) -> Vec<KeyCode> {
    let mut keys = Vec::new();
    for event in events {
        if let RecordedInputAction::KeyDown { key_code } | RecordedInputAction::KeyUp { key_code } =
            event.action
            && !keys.contains(&key_code)
        {
            keys.push(key_code);
        }
    }
    keys
}

/// Collects every distinct mouse button referenced by a recorded event slice.
pub fn collect_recorded_mouse_buttons(events: &[RecordedInputEvent]) -> Vec<MouseButton> {
    let mut buttons = Vec::new();
    for event in events {
        if let RecordedInputAction::MouseDown { mouse_button }
        | RecordedInputAction::MouseUp { mouse_button } = event.action
            && !buttons.contains(&mouse_button)
        {
            buttons.push(mouse_button);
        }
    }
    buttons
}

/// Returns the total duration of `events` in microseconds.
pub fn recording_duration_us(events: &[RecordedInputEvent]) -> u64 {
    events.last().map(|event| event.at_us).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_coords_validation_accepts_multi_monitor_offsets_and_rejects_extremes() {
        assert!(validate_screen_coords(0, 0).is_ok());
        assert!(validate_screen_coords(-1920, 1080).is_ok());
        assert!(validate_screen_coords(3840, 2160).is_ok());
        assert!(validate_screen_coords(MAX_SCREEN_COORD_PX + 1, 0).is_err());
        assert!(validate_screen_coords(0, MIN_SCREEN_COORD_PX - 1).is_err());
    }

    #[test]
    fn recorded_events_validation_checks_monotonicity_and_collects_inputs() {
        let valid_events = vec![
            RecordedInputEvent {
                at_us: 0,
                action: RecordedInputAction::KeyDown {
                    key_code: KeyCode::LeftShift,
                },
            },
            RecordedInputEvent {
                at_us: 12_500,
                action: RecordedInputAction::MouseMoveAbsolute {
                    x_px: 640,
                    y_px: 360,
                },
            },
            RecordedInputEvent {
                at_us: 20_000,
                action: RecordedInputAction::MouseDown {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 35_000,
                action: RecordedInputAction::MouseUp {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 50_000,
                action: RecordedInputAction::KeyUp {
                    key_code: KeyCode::LeftShift,
                },
            },
        ];
        assert!(validate_recorded_events(&valid_events).is_ok());
        assert_eq!(recording_duration_us(&valid_events), 50_000);
        assert_eq!(
            collect_recorded_keys(&valid_events),
            vec![KeyCode::LeftShift]
        );
        assert_eq!(
            collect_recorded_mouse_buttons(&valid_events),
            vec![MouseButton::Left]
        );

        let non_monotonic = vec![
            RecordedInputEvent {
                at_us: 5_000,
                action: RecordedInputAction::MouseScroll { vertical_steps: 1 },
            },
            RecordedInputEvent {
                at_us: 4_999,
                action: RecordedInputAction::MouseScroll { vertical_steps: -1 },
            },
        ];
        assert!(validate_recorded_events(&non_monotonic).is_err());
    }
}
