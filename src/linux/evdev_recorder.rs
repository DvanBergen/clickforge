use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use clickforge_sdk::{
    InputTrigger, KeyCode, MAX_RECORDED_EVENTS, MAX_RECORDING_DURATION_US, MouseButton,
    RecordedInputAction, RecordedInputEvent,
};

use crate::models::RecordingCaptureOptions;

/// Reason why an active `evdev` recording session stopped automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingStopReason {
    UserStopped,
    StopHotkey,
    KillSwitch,
    MaxEventsReached,
    MaxDurationReached,
}

struct ActiveRecordingSession {
    started_at: Instant,
    options: RecordingCaptureOptions,
    stop_key: Option<KeyCode>,
    kill_switch_key: Option<KeyCode>,
    events: Vec<RecordedInputEvent>,
    pressed_keys: Vec<KeyCode>,
    pressed_buttons: Vec<MouseButton>,
    stop_reason: Option<RecordingStopReason>,
}

/// Lock-free fast-path recorder tapped inside the `evdev` input thread.
///
/// When idle, checking `is_recording()` is a single relaxed/acquire atomic load with zero allocation.
pub struct InputRecorder {
    is_recording: AtomicBool,
    live_event_count: AtomicU64,
    live_elapsed_ms: AtomicU64,
    session: Mutex<Option<ActiveRecordingSession>>,
}

impl Default for InputRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl InputRecorder {
    /// Creates an idle input recorder ready to start capturing physical `evdev` events.
    pub fn new() -> Self {
        Self {
            is_recording: AtomicBool::new(false),
            live_event_count: AtomicU64::new(0),
            live_elapsed_ms: AtomicU64::new(0),
            session: Mutex::new(None),
        }
    }

    /// Returns true while a recording session is actively capturing physical input.
    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::Acquire)
    }

    /// Returns the number of events captured in the current session.
    pub fn live_event_count(&self) -> u64 {
        self.live_event_count.load(Ordering::Relaxed)
    }

    /// Returns the elapsed capture time in milliseconds for the current session.
    pub fn live_elapsed_ms(&self) -> u64 {
        self.live_elapsed_ms.load(Ordering::Relaxed)
    }

    /// Starts a fresh recording session using the provided capture filters and stop keys.
    pub fn start(
        &self,
        options: RecordingCaptureOptions,
        stop_key: Option<KeyCode>,
        kill_switch_key: Option<KeyCode>,
    ) {
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(ActiveRecordingSession {
            started_at: Instant::now(),
            options,
            stop_key,
            kill_switch_key,
            events: Vec::with_capacity(256),
            pressed_keys: Vec::new(),
            pressed_buttons: Vec::new(),
            stop_reason: None,
        });
        self.live_event_count.store(0, Ordering::Relaxed);
        self.live_elapsed_ms.store(0, Ordering::Relaxed);
        self.is_recording.store(true, Ordering::Release);
    }

    /// Records a physical key or mouse button transition (press/release).
    pub fn record_trigger_transition(&self, trigger: InputTrigger, is_pressed: bool) {
        if !self.is_recording.load(Ordering::Acquire) {
            return;
        }
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(active) = guard.as_mut() else {
            return;
        };
        if active.stop_reason.is_some() {
            return;
        }

        if is_pressed && let InputTrigger::Key(pressed_key) = trigger {
            if active.kill_switch_key == Some(pressed_key) {
                active.stop_reason = Some(RecordingStopReason::KillSwitch);
                self.is_recording.store(false, Ordering::Release);
                return;
            }
            if active.stop_key == Some(pressed_key) {
                active.stop_reason = Some(RecordingStopReason::StopHotkey);
                self.is_recording.store(false, Ordering::Release);
                return;
            }
        }

        let elapsed_us = current_elapsed_us(active.started_at);
        if elapsed_us > MAX_RECORDING_DURATION_US {
            active.stop_reason = Some(RecordingStopReason::MaxDurationReached);
            self.is_recording.store(false, Ordering::Release);
            return;
        }

        let action = match trigger {
            InputTrigger::Key(key_code) => {
                if !active.options.record_keyboard {
                    return;
                }
                if is_pressed {
                    if !active.pressed_keys.contains(&key_code) {
                        active.pressed_keys.push(key_code);
                    }
                    RecordedInputAction::KeyDown { key_code }
                } else {
                    if !active.pressed_keys.contains(&key_code) {
                        return;
                    }
                    active.pressed_keys.retain(|held| *held != key_code);
                    RecordedInputAction::KeyUp { key_code }
                }
            }
            InputTrigger::Mouse(mouse_button) => {
                if !active.options.record_mouse_buttons {
                    return;
                }
                if is_pressed {
                    if !active.pressed_buttons.contains(&mouse_button) {
                        active.pressed_buttons.push(mouse_button);
                    }
                    RecordedInputAction::MouseDown { mouse_button }
                } else {
                    if !active.pressed_buttons.contains(&mouse_button) {
                        return;
                    }
                    active.pressed_buttons.retain(|held| *held != mouse_button);
                    RecordedInputAction::MouseUp { mouse_button }
                }
            }
        };

        self.push_event_locked(active, elapsed_us, action);
    }

    /// Records a `SYN_REPORT`-batched relative mouse movement frame `(delta_x_px, delta_y_px)`.
    pub fn record_mouse_move_relative(&self, delta_x_px: i32, delta_y_px: i32) {
        if (delta_x_px == 0 && delta_y_px == 0) || !self.is_recording.load(Ordering::Acquire) {
            return;
        }
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(active) = guard.as_mut() else {
            return;
        };
        if active.stop_reason.is_some() || !active.options.record_mouse_motion {
            return;
        }
        let elapsed_us = current_elapsed_us(active.started_at);
        if elapsed_us > MAX_RECORDING_DURATION_US {
            active.stop_reason = Some(RecordingStopReason::MaxDurationReached);
            self.is_recording.store(false, Ordering::Release);
            return;
        }
        self.push_event_locked(
            active,
            elapsed_us,
            RecordedInputAction::MouseMoveRelative {
                delta_x_px,
                delta_y_px,
            },
        );
    }

    /// Records a vertical scroll wheel step event.
    pub fn record_mouse_scroll(&self, vertical_steps: i32) {
        if vertical_steps == 0 || !self.is_recording.load(Ordering::Acquire) {
            return;
        }
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(active) = guard.as_mut() else {
            return;
        };
        if active.stop_reason.is_some() || !active.options.record_mouse_scroll {
            return;
        }
        let elapsed_us = current_elapsed_us(active.started_at);
        if elapsed_us > MAX_RECORDING_DURATION_US {
            active.stop_reason = Some(RecordingStopReason::MaxDurationReached);
            self.is_recording.store(false, Ordering::Release);
            return;
        }
        self.push_event_locked(
            active,
            elapsed_us,
            RecordedInputAction::MouseScroll { vertical_steps },
        );
    }

    /// Returns the automatic stop reason if the session stopped itself (e.g. via hotkey).
    pub fn pending_auto_stop_reason(&self) -> Option<RecordingStopReason> {
        let guard = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.as_ref().and_then(|active| active.stop_reason)
    }

    /// Ends the recording session, normalizes start time to 0 us, and auto-releases held inputs.
    pub fn stop_and_drain(&self) -> (Vec<RecordedInputEvent>, RecordingStopReason) {
        self.is_recording.store(false, Ordering::Release);
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(mut active) = guard.take() else {
            return (Vec::new(), RecordingStopReason::UserStopped);
        };
        let stop_reason = active
            .stop_reason
            .unwrap_or(RecordingStopReason::UserStopped);

        let final_elapsed_us = active.events.last().map(|event| event.at_us).unwrap_or(0);
        for button in active.pressed_buttons.drain(..).rev() {
            active.events.push(RecordedInputEvent {
                at_us: final_elapsed_us,
                action: RecordedInputAction::MouseUp {
                    mouse_button: button,
                },
            });
        }
        for key in active.pressed_keys.drain(..).rev() {
            active.events.push(RecordedInputEvent {
                at_us: final_elapsed_us,
                action: RecordedInputAction::KeyUp { key_code: key },
            });
        }

        if let Some(first_at_us) = active.events.first().map(|event| event.at_us)
            && first_at_us > 0
        {
            for event in &mut active.events {
                event.at_us = event.at_us.saturating_sub(first_at_us);
            }
        }
        self.live_event_count.store(0, Ordering::Relaxed);
        self.live_elapsed_ms.store(0, Ordering::Relaxed);
        (active.events, stop_reason)
    }

    fn push_event_locked(
        &self,
        active: &mut ActiveRecordingSession,
        elapsed_us: u64,
        action: RecordedInputAction,
    ) {
        if active.events.len() >= MAX_RECORDED_EVENTS {
            active.stop_reason = Some(RecordingStopReason::MaxEventsReached);
            self.is_recording.store(false, Ordering::Release);
            return;
        }
        let clamped_us = active
            .events
            .last()
            .map(|last| elapsed_us.max(last.at_us))
            .unwrap_or(elapsed_us);
        active.events.push(RecordedInputEvent {
            at_us: clamped_us,
            action,
        });
        self.live_event_count
            .store(active.events.len() as u64, Ordering::Relaxed);
        self.live_elapsed_ms
            .store(clamped_us / 1_000, Ordering::Relaxed);
    }
}

fn current_elapsed_us(started_at: Instant) -> u64 {
    u64::try_from(started_at.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Feeds a raw `evdev` batch into `recorder`, pairing `REL_X`/`REL_Y` frames on `SYN_REPORT`.
pub(crate) fn tap_evdev_batch(recorder: &InputRecorder, events: &[evdev::InputEvent]) {
    use crate::linux::evdev_keymap::evdev_to_trigger;
    use evdev::{EventSummary, RelativeAxisCode};

    if !recorder.is_recording() {
        return;
    }
    let mut pending_dx: i32 = 0;
    let mut pending_dy: i32 = 0;

    for input_event in events {
        match input_event.destructure() {
            EventSummary::Key(_, evdev_code, event_value) => {
                let is_pressed = match event_value {
                    1 => true,
                    0 => false,
                    _ => continue,
                };
                if let Some(trigger) = evdev_to_trigger(evdev_code) {
                    if pending_dx != 0 || pending_dy != 0 {
                        recorder.record_mouse_move_relative(pending_dx, pending_dy);
                        pending_dx = 0;
                        pending_dy = 0;
                    }
                    recorder.record_trigger_transition(trigger, is_pressed);
                }
            }
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, value) => {
                pending_dx = pending_dx.saturating_add(value);
            }
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, value) => {
                pending_dy = pending_dy.saturating_add(value);
            }
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_WHEEL, value) => {
                recorder.record_mouse_scroll(value);
            }
            EventSummary::Synchronization(_, _, _) if pending_dx != 0 || pending_dy != 0 => {
                recorder.record_mouse_move_relative(pending_dx, pending_dy);
                pending_dx = 0;
                pending_dy = 0;
            }
            _ => {}
        }
    }

    if pending_dx != 0 || pending_dy != 0 {
        recorder.record_mouse_move_relative(pending_dx, pending_dy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_captures_transitions_motion_auto_releases_and_strips_stop_hotkey() {
        let recorder = InputRecorder::new();
        recorder.start(
            RecordingCaptureOptions::default(),
            Some(KeyCode::F9),
            Some(KeyCode::F8),
        );
        recorder.record_trigger_transition(InputTrigger::Key(KeyCode::LeftShift), true);
        recorder.record_mouse_move_relative(12, -4);
        recorder.record_trigger_transition(InputTrigger::Mouse(MouseButton::Left), true);
        recorder.record_mouse_scroll(-2);
        // Pressing F9 stops without recording F9 itself.
        recorder.record_trigger_transition(InputTrigger::Key(KeyCode::F9), true);
        assert!(!recorder.is_recording());
        assert_eq!(
            recorder.pending_auto_stop_reason(),
            Some(RecordingStopReason::StopHotkey)
        );

        let (events, reason) = recorder.stop_and_drain();
        assert_eq!(reason, RecordingStopReason::StopHotkey);
        assert_eq!(events.first().map(|event| event.at_us), Some(0));
        assert!(!events.iter().any(|event| matches!(
            event.action,
            RecordedInputAction::KeyDown {
                key_code: KeyCode::F9
            }
        )));
        // Held mouse button and Shift key must be auto-released at the end.
        assert!(events.iter().any(|event| matches!(
            event.action,
            RecordedInputAction::MouseUp {
                mouse_button: MouseButton::Left
            }
        )));
        assert!(events.iter().any(|event| matches!(
            event.action,
            RecordedInputAction::KeyUp {
                key_code: KeyCode::LeftShift
            }
        )));
    }
}
