use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use clickforge_sdk::{KeyCode, MouseButton};

use crate::models::{InputError, InputSink};

#[derive(Default)]
struct SharedInputOwnershipCounts {
    mouse_button_holders: HashMap<MouseButton, usize>,
    key_code_holders: HashMap<KeyCode, usize>,
}

/// Shared refcount tracker across concurrent script workers sharing one physical `InputSink`.
#[derive(Default)]
pub(crate) struct WorkerInputOwnershipRegistry {
    counts: Mutex<SharedInputOwnershipCounts>,
}

impl WorkerInputOwnershipRegistry {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Clears all tracked worker holds after a global Emergency Stop or shutdown release.
    pub(crate) fn clear_all(&self) {
        let mut guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.mouse_button_holders.clear();
        guard.key_code_holders.clear();
    }

    fn increment_mouse_holder(&self, mouse_button: MouseButton) {
        let mut guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let holder_count = guard.mouse_button_holders.entry(mouse_button).or_insert(0);
        *holder_count = holder_count.saturating_add(1);
    }

    fn decrement_mouse_holder_and_check_zero(&self, mouse_button: MouseButton) -> bool {
        let mut guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(holder_count) = guard.mouse_button_holders.get_mut(&mouse_button) else {
            return true;
        };
        *holder_count = holder_count.saturating_sub(1);
        if *holder_count == 0 {
            guard.mouse_button_holders.remove(&mouse_button);
            return true;
        }
        false
    }

    fn has_any_mouse_holder(&self, mouse_button: MouseButton) -> bool {
        let guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .mouse_button_holders
            .get(&mouse_button)
            .copied()
            .unwrap_or(0)
            > 0
    }

    fn increment_key_holder(&self, key_code: KeyCode) {
        let mut guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let holder_count = guard.key_code_holders.entry(key_code).or_insert(0);
        *holder_count = holder_count.saturating_add(1);
    }

    fn decrement_key_holder_and_check_zero(&self, key_code: KeyCode) -> bool {
        let mut guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(holder_count) = guard.key_code_holders.get_mut(&key_code) else {
            return true;
        };
        *holder_count = holder_count.saturating_sub(1);
        if *holder_count == 0 {
            guard.key_code_holders.remove(&key_code);
            return true;
        }
        false
    }

    fn has_any_key_holder(&self, key_code: KeyCode) -> bool {
        let guard = self
            .counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.key_code_holders.get(&key_code).copied().unwrap_or(0) > 0
    }
}

#[derive(Default)]
struct ScopedWorkerHeldInputs {
    mouse_buttons: Vec<MouseButton>,
    key_codes: Vec<KeyCode>,
}

/// Per-worker `InputSink` wrapper that releases only the keys and buttons pressed by this worker.
///
/// Stopping one script never releases keys held by another concurrent script or globally drains
/// `UinputInjector::release_all_pressed()`.
pub(crate) struct ScopedInputSink {
    inner_sink: Arc<dyn InputSink>,
    ownership_registry: Arc<WorkerInputOwnershipRegistry>,
    held_inputs: Mutex<ScopedWorkerHeldInputs>,
}

impl ScopedInputSink {
    pub(crate) fn new(
        inner_sink: Arc<dyn InputSink>,
        ownership_registry: Arc<WorkerInputOwnershipRegistry>,
    ) -> Self {
        Self {
            inner_sink,
            ownership_registry,
            held_inputs: Mutex::new(ScopedWorkerHeldInputs::default()),
        }
    }
}

impl InputSink for ScopedInputSink {
    fn mouse_down(&self, mouse_button: MouseButton) -> Result<(), InputError> {
        self.inner_sink.mouse_down(mouse_button)?;
        let mut guard = self
            .held_inputs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !guard.mouse_buttons.contains(&mouse_button) {
            guard.mouse_buttons.push(mouse_button);
            self.ownership_registry.increment_mouse_holder(mouse_button);
        }
        Ok(())
    }

    fn mouse_up(&self, mouse_button: MouseButton) -> Result<(), InputError> {
        let should_emit_release = {
            let mut guard = self
                .held_inputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(position) = guard
                .mouse_buttons
                .iter()
                .position(|held| *held == mouse_button)
            {
                guard.mouse_buttons.swap_remove(position);
                self.ownership_registry
                    .decrement_mouse_holder_and_check_zero(mouse_button)
            } else {
                !self.ownership_registry.has_any_mouse_holder(mouse_button)
            }
        };
        if should_emit_release {
            self.inner_sink.mouse_up(mouse_button)?;
        }
        Ok(())
    }

    fn mouse_move_relative(&self, delta_x_px: i32, delta_y_px: i32) -> Result<(), InputError> {
        self.inner_sink.mouse_move_relative(delta_x_px, delta_y_px)
    }

    fn mouse_move_absolute(&self, x_px: i32, y_px: i32) -> Result<(), InputError> {
        self.inner_sink.mouse_move_absolute(x_px, y_px)
    }

    fn mouse_scroll(&self, vertical_steps: i32) -> Result<(), InputError> {
        self.inner_sink.mouse_scroll(vertical_steps)
    }

    fn key_down(&self, key_code: KeyCode) -> Result<(), InputError> {
        self.inner_sink.key_down(key_code)?;
        let mut guard = self
            .held_inputs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !guard.key_codes.contains(&key_code) {
            guard.key_codes.push(key_code);
            self.ownership_registry.increment_key_holder(key_code);
        }
        Ok(())
    }

    fn key_up(&self, key_code: KeyCode) -> Result<(), InputError> {
        let should_emit_release = {
            let mut guard = self
                .held_inputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(position) = guard.key_codes.iter().position(|held| *held == key_code) {
                guard.key_codes.swap_remove(position);
                self.ownership_registry
                    .decrement_key_holder_and_check_zero(key_code)
            } else {
                !self.ownership_registry.has_any_key_holder(key_code)
            }
        };
        if should_emit_release {
            self.inner_sink.key_up(key_code)?;
        }
        Ok(())
    }

    fn release_all_pressed(&self) -> Result<(), InputError> {
        let (released_buttons, released_keys) = {
            let mut guard = self
                .held_inputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let buttons_to_release: Vec<MouseButton> = guard
                .mouse_buttons
                .drain(..)
                .filter(|button| {
                    self.ownership_registry
                        .decrement_mouse_holder_and_check_zero(*button)
                })
                .collect();
            let keys_to_release: Vec<KeyCode> = guard
                .key_codes
                .drain(..)
                .filter(|key_code| {
                    self.ownership_registry
                        .decrement_key_holder_and_check_zero(*key_code)
                })
                .collect();
            (buttons_to_release, keys_to_release)
        };

        let mut first_error: Option<InputError> = None;
        for mouse_button in released_buttons {
            if let Err(release_error) = self.inner_sink.mouse_up(mouse_button)
                && first_error.is_none()
            {
                first_error = Some(release_error);
            }
        }
        for key_code in released_keys {
            if let Err(release_error) = self.inner_sink.key_up(key_code)
                && first_error.is_none()
            {
                first_error = Some(release_error);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum SinkOp {
        MouseDown(MouseButton),
        MouseUp(MouseButton),
        MouseMoveAbsolute(i32, i32),
        KeyDown(KeyCode),
        KeyUp(KeyCode),
        GlobalReleaseAll,
    }

    #[derive(Default)]
    struct TracingInputSink {
        operations: Mutex<Vec<SinkOp>>,
    }

    impl TracingInputSink {
        fn snapshot(&self) -> Vec<SinkOp> {
            self.operations
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default()
        }
    }

    impl InputSink for TracingInputSink {
        fn mouse_down(&self, mouse_button: MouseButton) -> Result<(), InputError> {
            if let Ok(mut guard) = self.operations.lock() {
                guard.push(SinkOp::MouseDown(mouse_button));
            }
            Ok(())
        }
        fn mouse_up(&self, mouse_button: MouseButton) -> Result<(), InputError> {
            if let Ok(mut guard) = self.operations.lock() {
                guard.push(SinkOp::MouseUp(mouse_button));
            }
            Ok(())
        }
        fn mouse_move_relative(
            &self,
            _delta_x_px: i32,
            _delta_y_px: i32,
        ) -> Result<(), InputError> {
            Ok(())
        }
        fn mouse_move_absolute(&self, x_px: i32, y_px: i32) -> Result<(), InputError> {
            if let Ok(mut guard) = self.operations.lock() {
                guard.push(SinkOp::MouseMoveAbsolute(x_px, y_px));
            }
            Ok(())
        }
        fn mouse_scroll(&self, _vertical_steps: i32) -> Result<(), InputError> {
            Ok(())
        }
        fn key_down(&self, key_code: KeyCode) -> Result<(), InputError> {
            if let Ok(mut guard) = self.operations.lock() {
                guard.push(SinkOp::KeyDown(key_code));
            }
            Ok(())
        }
        fn key_up(&self, key_code: KeyCode) -> Result<(), InputError> {
            if let Ok(mut guard) = self.operations.lock() {
                guard.push(SinkOp::KeyUp(key_code));
            }
            Ok(())
        }
        fn release_all_pressed(&self) -> Result<(), InputError> {
            if let Ok(mut guard) = self.operations.lock() {
                guard.push(SinkOp::GlobalReleaseAll);
            }
            Ok(())
        }
    }

    #[test]
    fn scoped_sink_releases_only_its_own_inputs_and_respects_shared_holds() -> Result<(), InputError>
    {
        let base_sink = Arc::new(TracingInputSink::default());
        let registry = Arc::new(WorkerInputOwnershipRegistry::new());
        let worker_alpha = ScopedInputSink::new(Arc::clone(&base_sink) as _, Arc::clone(&registry));
        let worker_beta = ScopedInputSink::new(Arc::clone(&base_sink) as _, Arc::clone(&registry));

        worker_alpha.key_down(KeyCode::W)?;
        worker_alpha.key_down(KeyCode::LeftShift)?;
        worker_alpha.mouse_down(MouseButton::Left)?;
        worker_alpha.mouse_move_absolute(1280, 720)?;

        worker_beta.key_down(KeyCode::E)?;
        worker_beta.key_down(KeyCode::LeftShift)?;

        // Stopping worker_beta releases E only; W, Left Mouse, and shared LeftShift stay held.
        worker_beta.release_all_pressed()?;
        let ops_after_beta_stop = base_sink.snapshot();
        assert!(ops_after_beta_stop.contains(&SinkOp::MouseMoveAbsolute(1280, 720)));
        assert!(!ops_after_beta_stop.contains(&SinkOp::GlobalReleaseAll));
        assert!(ops_after_beta_stop.contains(&SinkOp::KeyUp(KeyCode::E)));
        assert!(!ops_after_beta_stop.contains(&SinkOp::KeyUp(KeyCode::W)));
        assert!(!ops_after_beta_stop.contains(&SinkOp::KeyUp(KeyCode::LeftShift)));
        assert!(!ops_after_beta_stop.contains(&SinkOp::MouseUp(MouseButton::Left)));

        // Stopping worker_alpha now releases W, LeftShift, and Left Mouse without calling global release_all.
        worker_alpha.release_all_pressed()?;
        let ops_after_alpha_stop = base_sink.snapshot();
        assert!(!ops_after_alpha_stop.contains(&SinkOp::GlobalReleaseAll));
        assert!(ops_after_alpha_stop.contains(&SinkOp::KeyUp(KeyCode::W)));
        assert!(ops_after_alpha_stop.contains(&SinkOp::KeyUp(KeyCode::LeftShift)));
        assert!(ops_after_alpha_stop.contains(&SinkOp::MouseUp(MouseButton::Left)));
        Ok(())
    }
}
