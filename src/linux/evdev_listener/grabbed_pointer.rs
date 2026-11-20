use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;

use clickforge_sdk::InputTrigger;
use evdev::{EventSummary, InputEvent, SynchronizationCode};

use crate::linux::evdev_keymap::{evdev_to_trigger, trigger_to_evdev};
use crate::linux::trigger_interceptor::{GrabbedEventDecision, classify_grabbed_pointer_event};
use crate::linux::uinput_injector::UinputInjector;
use crate::models::runtime_contracts::TriggerInterceptSpec;

use super::device_pool::MonitoredInputDevice;
use super::physical_state::{SharedPhysicalInputState, record_device_trigger_transition};
use super::{KEY_STATE_PRESSED, KEY_STATE_RELEASED};

const FORWARDED_FRAME_INITIAL_CAPACITY: usize = 16;

pub(super) fn process_grabbed_batch(
    events: &[InputEvent],
    intercept_spec: TriggerInterceptSpec,
    uinput_injector: Option<&UinputInjector>,
    shared_state: &SharedPhysicalInputState,
    self_window_active_flag: &AtomicBool,
    monitored_device: &mut MonitoredInputDevice,
    event_sender: &SyncSender<(InputTrigger, bool)>,
) -> Result<(), String> {
    let Some(injector) = uinput_injector else {
        return Err("Missing virtual uinput injector while pointer grab was active.".to_string());
    };
    let mut forwarded_frame = Vec::with_capacity(FORWARDED_FRAME_INITIAL_CAPACITY);

    for input_event in events {
        let is_self_window_active = self_window_active_flag.load(Ordering::Acquire);
        match classify_grabbed_event_with_self_guard(
            *input_event,
            intercept_spec,
            shared_state,
            &mut monitored_device.is_suppressed_trigger_held,
            is_self_window_active,
        ) {
            GrabbedEventDecision::SuppressTrigger {
                trigger,
                is_pressed,
            } => {
                record_device_trigger_transition(
                    &mut monitored_device.pressed_triggers,
                    shared_state,
                    event_sender,
                    trigger,
                    is_pressed,
                );
            }
            GrabbedEventDecision::ForwardEvent { mapped_transition } => {
                if let Some((trigger, is_pressed)) = mapped_transition {
                    record_device_trigger_transition(
                        &mut monitored_device.pressed_triggers,
                        shared_state,
                        event_sender,
                        trigger,
                        is_pressed,
                    );
                }
                forwarded_frame.push(*input_event);
            }
            GrabbedEventDecision::FlushForwardedFrame => {
                if !forwarded_frame.is_empty() {
                    injector
                        .forward_raw_events(&forwarded_frame)
                        .map_err(|input_error| input_error.to_string())?;
                    forwarded_frame.clear();
                }
            }
            GrabbedEventDecision::Ignore => {}
        }
    }

    if !forwarded_frame.is_empty() {
        injector
            .forward_raw_events(&forwarded_frame)
            .map_err(|input_error| input_error.to_string())?;
    }
    Ok(())
}

pub(super) fn classify_grabbed_event_with_self_guard(
    input_event: InputEvent,
    intercept_spec: TriggerInterceptSpec,
    shared_state: &SharedPhysicalInputState,
    is_suppressed_trigger_held: &mut bool,
    is_self_window_active: bool,
) -> GrabbedEventDecision {
    if !is_self_window_active {
        return classify_grabbed_pointer_event(
            input_event,
            intercept_spec,
            shared_state,
            is_suppressed_trigger_held,
        );
    }
    classify_bypassed_grabbed_pointer_event(input_event, intercept_spec, is_suppressed_trigger_held)
}

fn classify_bypassed_grabbed_pointer_event(
    input_event: InputEvent,
    intercept_spec: TriggerInterceptSpec,
    is_suppressed_trigger_held: &mut bool,
) -> GrabbedEventDecision {
    let suppressed_evdev_code = trigger_to_evdev(intercept_spec.trigger_input);
    match input_event.destructure() {
        EventSummary::Key(_, evdev_code, event_value) => {
            if evdev_code == suppressed_evdev_code {
                return classify_bypassed_trigger_value(
                    intercept_spec.trigger_input,
                    event_value,
                    is_suppressed_trigger_held,
                );
            }
            let mapped_transition = map_bypassed_key_transition(evdev_code, event_value);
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

fn classify_bypassed_trigger_value(
    trigger_input: InputTrigger,
    event_value: i32,
    is_suppressed_trigger_held: &mut bool,
) -> GrabbedEventDecision {
    if event_value == KEY_STATE_RELEASED {
        if *is_suppressed_trigger_held {
            *is_suppressed_trigger_held = false;
            return GrabbedEventDecision::SuppressTrigger {
                trigger: trigger_input,
                is_pressed: false,
            };
        }
        return GrabbedEventDecision::ForwardEvent {
            mapped_transition: Some((trigger_input, false)),
        };
    }
    if event_value == KEY_STATE_PRESSED {
        return GrabbedEventDecision::ForwardEvent {
            mapped_transition: Some((trigger_input, true)),
        };
    }
    GrabbedEventDecision::Ignore
}

fn map_bypassed_key_transition(
    evdev_code: evdev::KeyCode,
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
    use clickforge_sdk::MouseButton;
    use evdev::{KeyCode as EvdevKeyCode, KeyEvent};

    use super::*;

    #[test]
    fn self_window_guard_forwards_clicks_and_drains_mid_flight_suppressed_release() {
        let primary_trigger = InputTrigger::Mouse(MouseButton::Left);
        let intercept_spec = TriggerInterceptSpec::new(primary_trigger, &[]);
        let shared_state = SharedPhysicalInputState::new();
        let mut is_suppressed_trigger_held = false;

        let left_down = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_PRESSED);
        let left_up = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_RELEASED);

        // Press started in game before pointer entered ClickForge -> suppressed.
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_down,
                intercept_spec,
                &shared_state,
                &mut is_suppressed_trigger_held,
                false,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: primary_trigger,
                is_pressed: true,
            }
        );
        assert!(is_suppressed_trigger_held);

        // Pointer enters ClickForge mid-hold: only the matching release is suppressed so uinput never sees an orphan release.
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_up,
                intercept_spec,
                &shared_state,
                &mut is_suppressed_trigger_held,
                true,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: primary_trigger,
                is_pressed: false,
            }
        );
        assert!(!is_suppressed_trigger_held);

        // Next click inside ClickForge is forwarded immediately with zero suppression.
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_down,
                intercept_spec,
                &shared_state,
                &mut is_suppressed_trigger_held,
                true,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, true)),
            }
        );
        assert!(!is_suppressed_trigger_held);
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_up,
                intercept_spec,
                &shared_state,
                &mut is_suppressed_trigger_held,
                true,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, false)),
            }
        );
    }

    #[test]
    fn per_pointer_suppression_flags_prevent_second_pointer_from_consuming_first_pointer_hold() {
        let primary_trigger = InputTrigger::Mouse(MouseButton::Left);
        let intercept_spec = TriggerInterceptSpec::new(
            primary_trigger,
            &[InputTrigger::Key(clickforge_sdk::KeyCode::LeftShift)],
        );
        let shared_state = SharedPhysicalInputState::new();
        let mut pointer_a_suppressed_held = false;
        let mut pointer_b_suppressed_held = false;

        let left_down = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_PRESSED);
        let left_up = *KeyEvent::new(EvdevKeyCode::BTN_LEFT, KEY_STATE_RELEASED);

        // Pointer A presses Left Mouse while Left Shift is held -> suppressed on Pointer A.
        shared_state.record_transition(InputTrigger::Key(clickforge_sdk::KeyCode::LeftShift), true);
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_down,
                intercept_spec,
                &shared_state,
                &mut pointer_a_suppressed_held,
                false,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: primary_trigger,
                is_pressed: true,
            }
        );
        assert!(pointer_a_suppressed_held);
        assert!(!pointer_b_suppressed_held);

        // Left Shift is released; Pointer B clicks Left Mouse normally -> forwarded on Pointer B.
        shared_state
            .record_transition(InputTrigger::Key(clickforge_sdk::KeyCode::LeftShift), false);
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_down,
                intercept_spec,
                &shared_state,
                &mut pointer_b_suppressed_held,
                false,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, true)),
            }
        );
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_up,
                intercept_spec,
                &shared_state,
                &mut pointer_b_suppressed_held,
                false,
            ),
            GrabbedEventDecision::ForwardEvent {
                mapped_transition: Some((primary_trigger, false)),
            }
        );

        // Pointer A's suppression flag remained intact, so releasing Pointer A still suppresses its release.
        assert!(pointer_a_suppressed_held);
        assert_eq!(
            classify_grabbed_event_with_self_guard(
                left_up,
                intercept_spec,
                &shared_state,
                &mut pointer_a_suppressed_held,
                false,
            ),
            GrabbedEventDecision::SuppressTrigger {
                trigger: primary_trigger,
                is_pressed: false,
            }
        );
        assert!(!pointer_a_suppressed_held);
    }
}
