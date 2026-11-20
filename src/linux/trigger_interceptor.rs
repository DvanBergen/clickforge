use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use clickforge_sdk::InputTrigger;
use evdev::{EventSummary, InputEvent, KeyCode as EvdevKeyCode, SynchronizationCode};

use crate::linux::evdev_keymap::{evdev_to_trigger, trigger_to_evdev};
use crate::models::runtime_contracts::{
    InputError, PhysicalInputReader, TriggerInterceptControl, TriggerInterceptSpec,
};

const GRAB_SYNC_ACK_TIMEOUT_MS: u64 = 120;
const KEY_STATE_RELEASED: i32 = 0;
const KEY_STATE_PRESSED: i32 = 1;

/// Decision produced when inspecting an `evdev` event from a grabbed physical pointer device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrabbedEventDecision {
    /// Suppress forwarding to the virtual mouse; still report the physical trigger transition.
    SuppressTrigger {
        trigger: InputTrigger,
        is_pressed: bool,
    },
    /// Forward the event to `/dev/uinput`, optionally also reporting a mapped physical transition.
    ForwardEvent {
        mapped_transition: Option<(InputTrigger, bool)>,
    },
    /// Flush accumulated forwarded events immediately as one synchronized `SYN_REPORT` frame.
    FlushForwardedFrame,
    /// Ignore raw scan/repeat/non-forwarded events.
    Ignore,
}

#[derive(Debug, Default)]
struct InterceptSyncState {
    desired_spec: Option<TriggerInterceptSpec>,
    active_spec: Option<TriggerInterceptSpec>,
    acknowledged_generation: u64,
    last_grab_error: Option<String>,
}

/// Safe RAII controller for optional `EVIOCGRAB` suppression of physical mouse triggers.
pub struct TriggerInterceptor {
    is_uinput_ready: bool,
    shutdown_flag: Arc<AtomicBool>,
    is_active_atomic: AtomicBool,
    desired_generation: AtomicU64,
    sync_state: Mutex<InterceptSyncState>,
    sync_condvar: Condvar,
}

impl TriggerInterceptor {
    /// Creates a new interceptor controller tied to `uinput` readiness and global shutdown.
    pub fn new(is_uinput_ready: bool, shutdown_flag: Arc<AtomicBool>) -> Self {
        Self {
            is_uinput_ready,
            shutdown_flag,
            is_active_atomic: AtomicBool::new(false),
            desired_generation: AtomicU64::new(0),
            sync_state: Mutex::new(InterceptSyncState::default()),
            sync_condvar: Condvar::new(),
        }
    }

    /// Returns the currently active hardware interception spec, if any pointer grab is active.
    pub fn active_intercept(&self) -> Option<TriggerInterceptSpec> {
        let guard = self
            .sync_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.active_spec
    }

    /// Takes and clears the most recent grab or forwarding error recorded by the listener.
    pub fn take_last_error(&self) -> Option<String> {
        let mut guard = self
            .sync_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.last_grab_error.take()
    }

    /// Returns the desired interception spec requested by the coordinator (`None` on shutdown).
    pub(crate) fn desired_intercept_snapshot(&self) -> (Option<TriggerInterceptSpec>, u64) {
        if self.shutdown_flag.load(Ordering::Acquire) {
            return (None, self.desired_generation.load(Ordering::Acquire));
        }
        let guard = self
            .sync_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let generation = self.desired_generation.load(Ordering::Acquire);
        (guard.desired_spec, generation)
    }

    /// Returns the monotonic request generation counter so the listener polls lock-free.
    pub(crate) fn desired_generation(&self) -> u64 {
        self.desired_generation.load(Ordering::Acquire)
    }

    /// Records the actual grab outcome applied by the evdev listener and wakes waiting callers.
    pub(crate) fn report_applied_state(
        &self,
        applied_spec: Option<TriggerInterceptSpec>,
        applied_generation: u64,
        grab_error: Option<String>,
    ) {
        let mut guard = self
            .sync_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.active_spec = applied_spec;
        if applied_generation > guard.acknowledged_generation {
            guard.acknowledged_generation = applied_generation;
        }
        guard.last_grab_error = grab_error;
        self.is_active_atomic
            .store(applied_spec.is_some(), Ordering::Release);
        self.sync_condvar.notify_all();
    }

    /// Forces the desired spec back to `None` after a runtime forwarding or device error.
    ///
    /// Returns the newly assigned generation so the listener can align its applied generation
    /// without re-running a redundant reconcile that would clear `last_grab_error`.
    pub(crate) fn force_deactivate_on_error(&self, error_detail: String) -> u64 {
        let mut guard = self
            .sync_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.desired_spec = None;
        guard.active_spec = None;
        guard.last_grab_error = Some(error_detail);
        let next_generation = self
            .desired_generation
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        guard.acknowledged_generation = next_generation;
        self.is_active_atomic.store(false, Ordering::Release);
        self.sync_condvar.notify_all();
        next_generation
    }
}

impl TriggerInterceptControl for TriggerInterceptor {
    fn set_intercept(&self, spec: Option<TriggerInterceptSpec>) -> Result<(), InputError> {
        if let Some(requested_spec) = spec {
            if !self.is_uinput_ready {
                return Err(InputError::DeviceUnavailable {
                    detail: "Cannot enable trigger interception while /dev/uinput is unavailable; refusing to grab physical mouse.".to_string(),
                });
            }
            if self.shutdown_flag.load(Ordering::Acquire) {
                return Ok(());
            }
            // Only grab physical pointer devices for mouse button triggers; never grab keyboards.
            if matches!(requested_spec.trigger_input, InputTrigger::Key(_)) {
                return self.set_intercept(None);
            }
        }

        let mut guard = self
            .sync_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.desired_spec = spec;
        guard.last_grab_error = None;
        let target_generation = self
            .desired_generation
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);

        let deadline = Instant::now() + Duration::from_millis(GRAB_SYNC_ACK_TIMEOUT_MS);
        while guard.acknowledged_generation < target_generation {
            let Some(remaining_duration) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (updated_guard, wait_result) = self
                .sync_condvar
                .wait_timeout(guard, remaining_duration)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard = updated_guard;
            if wait_result.timed_out() {
                break;
            }
        }

        if let Some(error_detail) = guard.last_grab_error.take() {
            return Err(InputError::DeviceUnavailable {
                detail: error_detail,
            });
        }
        Ok(())
    }

    fn is_intercept_active(&self) -> bool {
        self.is_active_atomic.load(Ordering::Acquire)
    }

    fn active_intercept(&self) -> Option<TriggerInterceptSpec> {
        TriggerInterceptor::active_intercept(self)
    }

    fn take_last_error(&self) -> Option<String> {
        TriggerInterceptor::take_last_error(self)
    }
}

impl Drop for TriggerInterceptor {
    fn drop(&mut self) {
        let _ = self.set_intercept(None);
    }
}

/// Classifies a single `evdev` event received from a grabbed physical pointer device.
pub fn classify_grabbed_pointer_event(
    input_event: InputEvent,
    intercept_spec: TriggerInterceptSpec,
    physical_input: &dyn PhysicalInputReader,
    is_suppressed_trigger_held: &mut bool,
) -> GrabbedEventDecision {
    let suppressed_evdev_code: EvdevKeyCode = trigger_to_evdev(intercept_spec.trigger_input);

    match input_event.destructure() {
        EventSummary::Key(_, evdev_code, event_value) => {
            if evdev_code == suppressed_evdev_code {
                return classify_trigger_key_value(
                    intercept_spec,
                    event_value,
                    physical_input,
                    is_suppressed_trigger_held,
                );
            }
            let mapped_transition = map_key_transition_if_press_or_release(evdev_code, event_value);
            GrabbedEventDecision::ForwardEvent { mapped_transition }
        }
        EventSummary::RelativeAxis(_, _, _) => GrabbedEventDecision::ForwardEvent {
            mapped_transition: None,
        },
        EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
            GrabbedEventDecision::FlushForwardedFrame
        }
        _ => GrabbedEventDecision::Ignore,
    }
}

fn classify_trigger_key_value(
    intercept_spec: TriggerInterceptSpec,
    event_value: i32,
    physical_input: &dyn PhysicalInputReader,
    is_suppressed_trigger_held: &mut bool,
) -> GrabbedEventDecision {
    if event_value == KEY_STATE_PRESSED {
        let are_required_inputs_held = intercept_spec
            .required_inputs_iter()
            .all(|required_input| physical_input.is_trigger_pressed(required_input));
        if are_required_inputs_held {
            *is_suppressed_trigger_held = true;
            return GrabbedEventDecision::SuppressTrigger {
                trigger: intercept_spec.trigger_input,
                is_pressed: true,
            };
        }
        *is_suppressed_trigger_held = false;
        return GrabbedEventDecision::ForwardEvent {
            mapped_transition: Some((intercept_spec.trigger_input, true)),
        };
    }
    if event_value == KEY_STATE_RELEASED {
        if *is_suppressed_trigger_held {
            *is_suppressed_trigger_held = false;
            return GrabbedEventDecision::SuppressTrigger {
                trigger: intercept_spec.trigger_input,
                is_pressed: false,
            };
        }
        return GrabbedEventDecision::ForwardEvent {
            mapped_transition: Some((intercept_spec.trigger_input, false)),
        };
    }
    GrabbedEventDecision::Ignore
}

fn map_key_transition_if_press_or_release(
    evdev_code: EvdevKeyCode,
    event_value: i32,
) -> Option<(InputTrigger, bool)> {
    let is_pressed = match event_value {
        KEY_STATE_PRESSED => true,
        KEY_STATE_RELEASED => false,
        _ => return None,
    };
    evdev_to_trigger(evdev_code).map(|trigger| (trigger, is_pressed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clickforge_sdk::{KeyCode, MouseButton};
    use evdev::{KeyEvent, RelativeAxisCode, RelativeAxisEvent, SynchronizationEvent};

    #[derive(Default)]
    struct MockChordPhysicalInput {
        is_left_shift_held: bool,
        is_right_mouse_held: bool,
    }

    impl PhysicalInputReader for MockChordPhysicalInput {
        fn is_mouse_pressed(&self, mouse_button: MouseButton) -> bool {
            mouse_button == MouseButton::Right && self.is_right_mouse_held
        }

        fn is_key_pressed(&self, key_code: KeyCode) -> bool {
            key_code == KeyCode::LeftShift && self.is_left_shift_held
        }
    }

    #[test]
    fn refuses_intercept_when_uinput_is_unavailable() {
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let interceptor = TriggerInterceptor::new(false, shutdown_flag);
        let result = interceptor.set_intercept(Some(TriggerInterceptSpec::new(
            InputTrigger::Mouse(MouseButton::Left),
            &[],
        )));
        assert!(result.is_err());
        assert!(!interceptor.is_intercept_active());
    }

    #[test]
    fn keyboard_trigger_does_not_grab_pointer_devices() {
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let interceptor = TriggerInterceptor::new(true, shutdown_flag);
        interceptor.report_applied_state(None, 1, None);
        let result = interceptor.set_intercept(Some(TriggerInterceptSpec::new(
            InputTrigger::Key(KeyCode::F6),
            &[],
        )));
        assert!(result.is_ok());
        assert!(!interceptor.is_intercept_active());
        assert_eq!(interceptor.active_intercept(), None);
    }

    #[test]
    fn grabbed_pointer_event_classifier_suppresses_trigger_and_forwards_motion_and_other_buttons() {
        let suppressed_trigger = InputTrigger::Mouse(MouseButton::Left);
        let intercept_spec = TriggerInterceptSpec::new(suppressed_trigger, &[]);
        let physical_input = MockChordPhysicalInput::default();
        let mut is_suppressed_trigger_held = false;

        let left_down = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_PRESSED);
        assert_eq!(
            classify_grabbed_pointer_event(
                left_down,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: suppressed_trigger,
                is_pressed: true,
            }
        );
        assert!(is_suppressed_trigger_held);

        let left_up = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_RELEASED);
        assert_eq!(
            classify_grabbed_pointer_event(
                left_up,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: suppressed_trigger,
                is_pressed: false,
            }
        );
        assert!(!is_suppressed_trigger_held);

        let right_down = *KeyEvent::new(EvdevKeyCode::BTN_RIGHT, KEY_STATE_PRESSED);
        assert_eq!(
            classify_grabbed_pointer_event(
                right_down,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((InputTrigger::Mouse(MouseButton::Right), true)),
            }
        );

        let motion_x = *RelativeAxisEvent::new(RelativeAxisCode::REL_X, 14);
        assert_eq!(
            classify_grabbed_pointer_event(
                motion_x,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: None,
            }
        );

        let wheel = *RelativeAxisEvent::new(RelativeAxisCode::REL_WHEEL, -1);
        assert_eq!(
            classify_grabbed_pointer_event(
                wheel,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: None,
            }
        );

        let syn_report = *SynchronizationEvent::new(SynchronizationCode::SYN_REPORT, 0);
        assert_eq!(
            classify_grabbed_pointer_event(
                syn_report,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::FlushForwardedFrame
        );
    }

    #[test]
    fn chord_aware_classifier_forwards_without_modifier_and_suppresses_matched_release_after_early_modifier_up()
     {
        let primary_trigger = InputTrigger::Mouse(MouseButton::Left);
        let intercept_spec =
            TriggerInterceptSpec::new(primary_trigger, &[InputTrigger::Key(KeyCode::LeftShift)]);
        let mut physical_input = MockChordPhysicalInput::default();
        let mut is_suppressed_trigger_held = false;

        let left_down = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_PRESSED);
        let left_up = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_RELEASED);

        // Without Left Shift held, normal clicking passes straight through to uinput.
        assert_eq!(
            classify_grabbed_pointer_event(
                left_down,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, true)),
            }
        );
        assert!(!is_suppressed_trigger_held);
        assert_eq!(
            classify_grabbed_pointer_event(
                left_up,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, false)),
            }
        );
        assert!(!is_suppressed_trigger_held);

        // With Left Shift held, Left Mouse down is suppressed.
        physical_input.is_left_shift_held = true;
        assert_eq!(
            classify_grabbed_pointer_event(
                left_down,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: primary_trigger,
                is_pressed: true,
            }
        );
        assert!(is_suppressed_trigger_held);

        // Releasing Left Shift mid-hold must still suppress the matching Left Mouse release.
        physical_input.is_left_shift_held = false;
        assert_eq!(
            classify_grabbed_pointer_event(
                left_up,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: primary_trigger,
                is_pressed: false,
            }
        );
        assert!(!is_suppressed_trigger_held);

        // Pressing Left Shift mid-hold after a forwarded Left Mouse press must still forward the release.
        assert_eq!(
            classify_grabbed_pointer_event(
                left_down,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, true)),
            }
        );
        assert!(!is_suppressed_trigger_held);

        physical_input.is_left_shift_held = true;
        assert_eq!(
            classify_grabbed_pointer_event(
                left_up,
                intercept_spec,
                &physical_input,
                &mut is_suppressed_trigger_held,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, false)),
            }
        );
        assert!(!is_suppressed_trigger_held);
    }

    #[test]
    fn set_intercept_and_listener_snapshot_never_drop_updates_under_lock_contention() {
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let interceptor = Arc::new(TriggerInterceptor::new(true, Arc::clone(&shutdown_flag)));
        let listener_interceptor = Arc::clone(&interceptor);
        let listener_shutdown = Arc::clone(&shutdown_flag);

        let listener_thread = std::thread::spawn(move || {
            let mut last_applied_generation: u64 = 0;
            while !listener_shutdown.load(Ordering::Acquire) {
                let current_generation = listener_interceptor.desired_generation();
                if current_generation == last_applied_generation {
                    std::hint::spin_loop();
                    continue;
                }
                let (desired_spec, snapshot_generation) =
                    listener_interceptor.desired_intercept_snapshot();
                last_applied_generation = snapshot_generation;
                listener_interceptor.report_applied_state(desired_spec, snapshot_generation, None);
            }
        });

        let left_spec = TriggerInterceptSpec::new(InputTrigger::Mouse(MouseButton::Left), &[]);
        let right_spec = TriggerInterceptSpec::new(
            InputTrigger::Mouse(MouseButton::Right),
            &[InputTrigger::Key(KeyCode::LeftShift)],
        );

        for iteration_index in 0..1_500u32 {
            let requested_spec = match iteration_index % 3 {
                0 => Some(left_spec),
                1 => Some(right_spec),
                _ => None,
            };
            let result = interceptor.set_intercept(requested_spec);
            assert!(result.is_ok(), "iteration {iteration_index}: {result:?}");
            assert_eq!(
                interceptor.active_intercept(),
                requested_spec,
                "active_intercept diverged at iteration {iteration_index}"
            );
            assert_eq!(
                interceptor.is_intercept_active(),
                requested_spec.is_some(),
                "is_intercept_active diverged at iteration {iteration_index}"
            );
        }

        shutdown_flag.store(true, Ordering::Release);
        let _ = listener_thread.join();
    }

    #[test]
    fn force_deactivate_and_trait_methods_expose_active_spec_and_last_error() {
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let interceptor = TriggerInterceptor::new(true, shutdown_flag);
        let trait_ref: &dyn TriggerInterceptControl = &interceptor;
        let left_spec = TriggerInterceptSpec::new(InputTrigger::Mouse(MouseButton::Left), &[]);

        interceptor.report_applied_state(Some(left_spec), 1, None);
        assert_eq!(trait_ref.active_intercept(), Some(left_spec));
        assert!(trait_ref.is_intercept_active());
        assert_eq!(trait_ref.take_last_error(), None);

        let error_generation =
            interceptor.force_deactivate_on_error("uinput forwarding failed".to_string());
        assert_eq!(error_generation, 1);
        assert_eq!(trait_ref.active_intercept(), None);
        assert!(!trait_ref.is_intercept_active());
        assert_eq!(
            interceptor.desired_intercept_snapshot(),
            (None, error_generation)
        );
        assert_eq!(
            trait_ref.take_last_error().as_deref(),
            Some("uinput forwarding failed")
        );
        assert_eq!(trait_ref.take_last_error(), None);

        // Deferred grab error recorded via report_applied_state is also surfaced via take_last_error.
        interceptor.report_applied_state(
            None,
            error_generation.saturating_add(1),
            Some("deferred grab failed".to_string()),
        );
        assert_eq!(
            trait_ref.take_last_error().as_deref(),
            Some("deferred grab failed")
        );
        assert_eq!(trait_ref.take_last_error(), None);
    }
}
