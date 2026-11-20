use std::sync::atomic::Ordering;

use clickforge_sdk::{InputTrigger, KeyCode};

use crate::engine::coordinator_loop::CoordinatorLoop;
use crate::models::TelemetryLevel;

impl CoordinatorLoop {
    pub(super) fn drain_input_events(&mut self) {
        let pre_capture_events: Vec<(InputTrigger, bool)> = {
            let mut guard = self
                .key_capture
                .pre_capture_input_events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.drain(..).collect()
        };
        for (input_trigger, is_pressed) in pre_capture_events {
            if is_pressed && let InputTrigger::Key(pressed_key) = input_trigger {
                self.handle_physical_key_press(pressed_key, false);
            }
        }

        let mut received_events = Vec::new();
        if let Some(receiver_arc) = self.key_capture.shared_input_event_receiver.as_ref() {
            let receiver_guard = receiver_arc
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            while let Ok(event) = receiver_guard.try_recv() {
                received_events.push(event);
            }
        }
        for (input_trigger, is_pressed) in received_events {
            if is_pressed && let InputTrigger::Key(pressed_key) = input_trigger {
                self.handle_physical_key_press(pressed_key, true);
            }
        }
    }

    pub(super) fn poll_physical_key_fallbacks(&mut self) {
        if self.key_capture.is_capturing.load(Ordering::SeqCst)
            && let Some((captured_key, sequence)) = self.physical_input.last_pressed_key_snapshot()
            && sequence > self.key_capture.baseline_sequence.load(Ordering::SeqCst)
        {
            self.complete_key_capture(captured_key);
        }

        if !self.telemetry.is_emergency_stopped()
            && let Some((script_name, kill_key)) = self.find_pressed_kill_switch_polled()
        {
            self.trigger_emergency_stop(&format!(
                "Hard Kill-Switch ({}) pressed for '{}'",
                kill_key.display_label(),
                script_name
            ));
            return;
        }

        if self.key_capture.shared_input_event_receiver.is_some()
            || self.key_capture.is_capturing.load(Ordering::SeqCst)
        {
            return;
        }
        let arm_keys: Vec<KeyCode> = self
            .scripts
            .iter()
            .filter(|script| script.is_enabled)
            .filter_map(|script| script.arm_toggle_key)
            .collect();
        for arm_key in arm_keys {
            let is_down = self.physical_input.is_key_pressed(arm_key);
            let was_down = self
                .polled_arm_key_state
                .insert(arm_key, is_down)
                .unwrap_or(false);
            if is_down && !was_down {
                self.toggle_scripts_bound_to_arm_key(arm_key);
            }
        }
    }

    fn handle_physical_key_press(&mut self, pressed_key: KeyCode, allow_key_capture: bool) {
        let kill_match = self
            .scripts
            .iter()
            .find(|script| script.is_enabled && script.kill_switch_key == Some(pressed_key))
            .map(|script| script.name.clone());
        if let Some(script_name) = kill_match {
            self.key_capture.is_capturing.store(false, Ordering::SeqCst);
            if !self.telemetry.is_emergency_stopped() {
                self.trigger_emergency_stop(&format!(
                    "Hard Kill-Switch ({}) pressed for '{}'",
                    pressed_key.display_label(),
                    script_name
                ));
            }
            return;
        }
        if self.key_capture.is_capturing.load(Ordering::SeqCst) {
            if !allow_key_capture || self.is_stale_capture_press(pressed_key) {
                return;
            }
            self.complete_key_capture(pressed_key);
            return;
        }
        self.toggle_scripts_bound_to_arm_key(pressed_key);
    }

    fn is_stale_capture_press(&self, pressed_key: KeyCode) -> bool {
        let baseline_sequence = self.key_capture.baseline_sequence.load(Ordering::SeqCst);
        let Some((last_key, last_sequence)) = self.physical_input.last_pressed_key_snapshot()
        else {
            return false;
        };
        last_key == pressed_key && last_sequence <= baseline_sequence
    }

    fn complete_key_capture(&mut self, pressed_key: KeyCode) {
        self.key_capture.is_capturing.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.key_capture.captured_key.lock() {
            *guard = (pressed_key != KeyCode::Escape).then_some(pressed_key);
        }
        self.telemetry.notify_ui_repaint();
    }

    fn find_pressed_kill_switch_polled(&self) -> Option<(String, KeyCode)> {
        for script in &self.scripts {
            let Some(kill_key) = script.kill_switch_key.filter(|_| script.is_enabled) else {
                continue;
            };
            if self.physical_input.is_key_pressed(kill_key) {
                return Some((script.name.clone(), kill_key));
            }
        }
        None
    }

    fn toggle_scripts_bound_to_arm_key(&mut self, arm_key: KeyCode) {
        if self.self_window_active_flag.load(Ordering::Acquire) {
            return;
        }
        let matches: Vec<(String, String)> = self
            .scripts
            .iter()
            .filter(|script| script.is_enabled && script.arm_toggle_key == Some(arm_key))
            .map(|script| (script.id.clone(), script.name.clone()))
            .collect();
        for (script_id, script_name) in matches {
            let next_armed = !self
                .arm_toggle_by_id
                .get(&script_id)
                .copied()
                .unwrap_or(true);
            self.arm_toggle_by_id.insert(script_id.clone(), next_armed);
            let state_label = if next_armed { "armed" } else { "disarmed" };
            self.telemetry.record_log(
                TelemetryLevel::Info,
                Some(script_id),
                format!(
                    "Script '{script_name}' {state_label} via {}.",
                    arm_key.display_label()
                ),
            );
        }
    }
}
