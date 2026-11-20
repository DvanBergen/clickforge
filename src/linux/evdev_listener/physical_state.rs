use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;

use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};

use crate::models::runtime_contracts::PhysicalInputReader;

const MOUSE_BUTTON_SLOT_COUNT: usize = 5;
const KEY_CODE_SLOT_COUNT: usize = 103;

/// Lock-free refcounted physical keyboard and mouse button state shared with the script engine.
///
/// Each key or mouse button tracks how many currently connected physical devices hold it down so
/// unplugging one device never leaves inputs stuck and never releases a trigger still held on
/// another device.
pub struct SharedPhysicalInputState {
    mouse_press_counts: [AtomicU32; MOUSE_BUTTON_SLOT_COUNT],
    key_press_counts: Vec<AtomicU32>,
    last_key_sequence: AtomicU64,
    last_pressed_key: Mutex<Option<(KeyCode, u64)>>,
}

impl Default for SharedPhysicalInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedPhysicalInputState {
    /// Initializes all physical mouse button and keyboard key refcounts to zero.
    pub fn new() -> Self {
        let mut key_press_counts = Vec::with_capacity(KEY_CODE_SLOT_COUNT);
        for _slot_index in 0..KEY_CODE_SLOT_COUNT {
            key_press_counts.push(AtomicU32::new(0));
        }
        Self {
            mouse_press_counts: std::array::from_fn(|_button_index| AtomicU32::new(0)),
            key_press_counts,
            last_key_sequence: AtomicU64::new(0),
            last_pressed_key: Mutex::new(None),
        }
    }

    /// Records a physical press or release transition from `evdev`.
    pub fn record_transition(&self, input_trigger: InputTrigger, is_pressed: bool) {
        if is_pressed {
            self.record_press(input_trigger);
        } else {
            let _ = self.record_release(input_trigger);
        }
    }

    /// Increments the active press refcount for `input_trigger` and updates key-capture sequence.
    pub(super) fn record_press(&self, input_trigger: InputTrigger) {
        match input_trigger {
            InputTrigger::Mouse(mouse_button) => {
                let button_slot = mouse_button_slot_index(mouse_button);
                if let Some(slot_atomic) = self.mouse_press_counts.get(button_slot) {
                    increment_press_count(slot_atomic);
                }
            }
            InputTrigger::Key(key_code) => {
                if let Some(key_slot) = key_code_slot_index(key_code)
                    && let Some(slot_atomic) = self.key_press_counts.get(key_slot)
                {
                    increment_press_count(slot_atomic);
                }
                let next_sequence = self
                    .last_key_sequence
                    .fetch_add(1, Ordering::AcqRel)
                    .saturating_add(1);
                let mut last_key_guard = self
                    .last_pressed_key
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *last_key_guard = Some((key_code, next_sequence));
            }
        }
    }

    /// Decrements the active press refcount for `input_trigger`, returning `true` if it hit zero.
    pub(super) fn record_release(&self, input_trigger: InputTrigger) -> bool {
        match input_trigger {
            InputTrigger::Mouse(mouse_button) => {
                let button_slot = mouse_button_slot_index(mouse_button);
                self.mouse_press_counts
                    .get(button_slot)
                    .is_some_and(decrement_press_count_to_zero)
            }
            InputTrigger::Key(key_code) => key_code_slot_index(key_code)
                .and_then(|key_slot| self.key_press_counts.get(key_slot))
                .is_some_and(decrement_press_count_to_zero),
        }
    }
}

impl PhysicalInputReader for SharedPhysicalInputState {
    fn is_mouse_pressed(&self, mouse_button: MouseButton) -> bool {
        let button_slot = mouse_button_slot_index(mouse_button);
        self.mouse_press_counts
            .get(button_slot)
            .is_some_and(|slot_atomic| slot_atomic.load(Ordering::Acquire) > 0)
    }

    fn is_key_pressed(&self, key_code: KeyCode) -> bool {
        let Some(key_slot) = key_code_slot_index(key_code) else {
            return false;
        };
        self.key_press_counts
            .get(key_slot)
            .is_some_and(|slot_atomic| slot_atomic.load(Ordering::Acquire) > 0)
    }

    fn last_pressed_key_snapshot(&self) -> Option<(KeyCode, u64)> {
        let last_key_guard = self
            .last_pressed_key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *last_key_guard
    }

    fn active_pressed_keys(&self) -> Vec<KeyCode> {
        let mut pressed_keys = Vec::new();
        for (slot_index, key_code) in KeyCode::all_keys().iter().enumerate() {
            let is_down = self
                .key_press_counts
                .get(slot_index)
                .is_some_and(|slot_atomic| slot_atomic.load(Ordering::Acquire) > 0);
            if is_down {
                pressed_keys.push(*key_code);
            }
        }
        pressed_keys
    }
}

/// Applies one physical device's press or release transition while deduplicating per-device state.
pub(super) fn record_device_trigger_transition(
    device_pressed_triggers: &mut HashSet<InputTrigger>,
    shared_state: &SharedPhysicalInputState,
    event_sender: &SyncSender<(InputTrigger, bool)>,
    input_trigger: InputTrigger,
    is_pressed: bool,
) {
    if is_pressed {
        if !device_pressed_triggers.insert(input_trigger) {
            return;
        }
        shared_state.record_press(input_trigger);
        let _ = event_sender.try_send((input_trigger, true));
        return;
    }

    if !device_pressed_triggers.remove(&input_trigger) {
        return;
    }
    if shared_state.record_release(input_trigger) {
        let _ = event_sender.try_send((input_trigger, false));
    }
}

/// Releases every trigger currently held by a disconnecting device and notifies on zero refcount.
pub(super) fn release_device_held_triggers(
    device_pressed_triggers: &mut HashSet<InputTrigger>,
    shared_state: &SharedPhysicalInputState,
    event_sender: &SyncSender<(InputTrigger, bool)>,
) {
    for held_trigger in device_pressed_triggers.drain() {
        if shared_state.record_release(held_trigger) {
            let _ = event_sender.try_send((held_trigger, false));
        }
    }
}

fn increment_press_count(slot_atomic: &AtomicU32) {
    let _ = slot_atomic.try_update(Ordering::AcqRel, Ordering::Acquire, |current_count| {
        Some(current_count.saturating_add(1))
    });
}

fn decrement_press_count_to_zero(slot_atomic: &AtomicU32) -> bool {
    let previous_result =
        slot_atomic.try_update(Ordering::AcqRel, Ordering::Acquire, |current_count| {
            if current_count == 0 {
                return None;
            }
            Some(current_count.saturating_sub(1))
        });
    matches!(previous_result, Ok(1))
}

fn mouse_button_slot_index(mouse_button: MouseButton) -> usize {
    match mouse_button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
        MouseButton::Side => 3,
        MouseButton::Extra => 4,
    }
}

fn key_code_slot_index(target_key_code: KeyCode) -> Option<usize> {
    KeyCode::all_keys()
        .iter()
        .position(|candidate| *candidate == target_key_code)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn shared_physical_state_tracks_mouse_keyboard_and_last_key_sequence() {
        let state = SharedPhysicalInputState::new();
        assert!(!state.is_mouse_pressed(MouseButton::Left));
        assert!(!state.is_key_pressed(KeyCode::F8));
        assert_eq!(state.last_pressed_key_snapshot(), None);

        state.record_transition(InputTrigger::Mouse(MouseButton::Left), true);
        state.record_transition(InputTrigger::Key(KeyCode::F8), true);
        assert!(state.is_mouse_pressed(MouseButton::Left));
        assert!(state.is_key_pressed(KeyCode::F8));
        assert_eq!(state.last_pressed_key_snapshot(), Some((KeyCode::F8, 1)));
        assert_eq!(state.active_pressed_keys(), vec![KeyCode::F8]);

        state.record_transition(InputTrigger::Key(KeyCode::F8), false);
        assert!(!state.is_key_pressed(KeyCode::F8));
        assert!(state.active_pressed_keys().is_empty());
        assert_eq!(state.last_pressed_key_snapshot(), Some((KeyCode::F8, 1)));
    }

    #[test]
    fn disconnecting_device_releases_held_triggers_and_emits_release_transitions() {
        let state = SharedPhysicalInputState::new();
        let (event_sender, event_receiver) = mpsc::sync_channel(16);
        let mut device_pressed = HashSet::new();

        let left_mouse = InputTrigger::Mouse(MouseButton::Left);
        let shift_key = InputTrigger::Key(KeyCode::LeftShift);
        record_device_trigger_transition(
            &mut device_pressed,
            &state,
            &event_sender,
            left_mouse,
            true,
        );
        // Duplicate press on the same device must not double-increment refcount.
        record_device_trigger_transition(
            &mut device_pressed,
            &state,
            &event_sender,
            left_mouse,
            true,
        );
        record_device_trigger_transition(
            &mut device_pressed,
            &state,
            &event_sender,
            shift_key,
            true,
        );

        assert!(state.is_mouse_pressed(MouseButton::Left));
        assert!(state.is_key_pressed(KeyCode::LeftShift));

        // Drain initial press events.
        let mut initial_events = Vec::new();
        while let Ok(event) = event_receiver.try_recv() {
            initial_events.push(event);
        }
        assert_eq!(initial_events, vec![(left_mouse, true), (shift_key, true)]);

        release_device_held_triggers(&mut device_pressed, &state, &event_sender);

        assert!(device_pressed.is_empty());
        assert!(!state.is_mouse_pressed(MouseButton::Left));
        assert!(!state.is_key_pressed(KeyCode::LeftShift));

        let mut release_events = Vec::new();
        while let Ok(event) = event_receiver.try_recv() {
            release_events.push(event);
        }
        assert_eq!(release_events.len(), 2);
        assert!(release_events.contains(&(left_mouse, false)));
        assert!(release_events.contains(&(shift_key, false)));
    }

    #[test]
    fn multi_device_refcount_stays_pressed_until_all_holding_devices_release_or_disconnect() {
        let state = SharedPhysicalInputState::new();
        let (event_sender, event_receiver) = mpsc::sync_channel(16);
        let mut device_a_pressed = HashSet::new();
        let mut device_b_pressed = HashSet::new();
        let left_mouse = InputTrigger::Mouse(MouseButton::Left);

        record_device_trigger_transition(
            &mut device_a_pressed,
            &state,
            &event_sender,
            left_mouse,
            true,
        );
        record_device_trigger_transition(
            &mut device_b_pressed,
            &state,
            &event_sender,
            left_mouse,
            true,
        );
        while event_receiver.try_recv().is_ok() {}

        // Device A disconnects while Device B still holds Left Mouse.
        release_device_held_triggers(&mut device_a_pressed, &state, &event_sender);
        assert!(state.is_mouse_pressed(MouseButton::Left));
        assert!(event_receiver.try_recv().is_err());

        // Once Device B releases Left Mouse, refcount drops to 0 and release event fires.
        record_device_trigger_transition(
            &mut device_b_pressed,
            &state,
            &event_sender,
            left_mouse,
            false,
        );
        assert!(!state.is_mouse_pressed(MouseButton::Left));
        assert_eq!(event_receiver.try_recv().ok(), Some((left_mouse, false)));
    }
}
