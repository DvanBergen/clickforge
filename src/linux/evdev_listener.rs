mod device_pool;
mod grabbed_pointer;
mod physical_state;

use std::collections::HashSet;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use clickforge_sdk::InputTrigger;
use evdev::{Device, EventSummary, InputEvent};
use tracing::{debug, error};

use crate::linux::VIRTUAL_DEVICE_NAME;
use crate::linux::evdev_keymap::evdev_to_trigger;
use crate::linux::evdev_recorder::{InputRecorder, tap_evdev_batch};
use crate::linux::trigger_interceptor::TriggerInterceptor;
use crate::linux::uinput_injector::UinputInjector;
use crate::models::runtime_contracts::TriggerInterceptSpec;

use device_pool::{GrabPointersOutcome, MonitoredDevicePool, discover_physical_input_devices};
use grabbed_pointer::process_grabbed_batch;
use physical_state::record_device_trigger_transition;

pub use physical_state::SharedPhysicalInputState;

const INPUT_EVENT_CHANNEL_CAPACITY: usize = 256;
const PASSIVE_IDLE_POLL_MS: u64 = 4;
const GRAB_IDLE_POLL_MICROS: u64 = 500;
const DEVICE_RESCAN_INTERVAL_MS: u64 = 3_000;
pub(super) const KEY_STATE_RELEASED: i32 = 0;
pub(super) const KEY_STATE_PRESSED: i32 = 1;

/// Initial readiness report returned synchronously when starting the `evdev` listener.
#[derive(Debug, Clone)]
pub struct EvdevListenerStatus {
    pub is_evdev_ready: bool,
    pub monitored_device_count: usize,
    pub evdev_error: Option<String>,
}

/// Scans physical `/dev/input/event*` devices and starts the non-blocking background input thread.
pub fn start_evdev_listener(
    shutdown_flag: Arc<AtomicBool>,
    self_window_active_flag: Arc<AtomicBool>,
    shared_state: Arc<SharedPhysicalInputState>,
    trigger_interceptor: Arc<TriggerInterceptor>,
    uinput_injector: Option<Arc<UinputInjector>>,
    input_recorder: Arc<InputRecorder>,
) -> (EvdevListenerStatus, Receiver<(InputTrigger, bool)>) {
    let (event_sender, event_receiver) = mpsc::sync_channel(INPUT_EVENT_CHANNEL_CAPACITY);
    let empty_existing_paths = HashSet::new();
    let (mut initial_devices, permission_denied_count) =
        discover_physical_input_devices(&empty_existing_paths);
    initial_devices.sort_by_key(|monitored| monitored.is_pointer);

    let monitored_device_count = initial_devices.len();
    let is_evdev_ready = monitored_device_count > 0;
    let evdev_error = build_initial_evdev_error(monitored_device_count, permission_denied_count);

    let listener_status = EvdevListenerStatus {
        is_evdev_ready,
        monitored_device_count,
        evdev_error,
    };

    let device_pool = MonitoredDevicePool {
        devices: initial_devices,
        uinput_injector,
    };

    let spawn_result = thread::Builder::new()
        .name("clickforge-evdev-listener".to_string())
        .spawn(move || {
            run_evdev_event_loop(
                device_pool,
                shutdown_flag,
                self_window_active_flag,
                shared_state,
                trigger_interceptor,
                input_recorder,
                event_sender,
            );
        });
    if let Err(spawn_error) = spawn_result {
        error!("Failed spawning evdev input listener thread: {spawn_error}");
    }

    (listener_status, event_receiver)
}

/// Returns true when a device name matches ClickForge's own virtual `uinput` device.
pub fn is_virtual_clickforge_device(device_name: &str) -> bool {
    let lower_name = device_name.to_ascii_lowercase();
    let lower_virtual_name = VIRTUAL_DEVICE_NAME.to_ascii_lowercase();
    lower_name.contains(&lower_virtual_name)
}

fn run_evdev_event_loop(
    mut device_pool: MonitoredDevicePool,
    shutdown_flag: Arc<AtomicBool>,
    self_window_active_flag: Arc<AtomicBool>,
    shared_state: Arc<SharedPhysicalInputState>,
    trigger_interceptor: Arc<TriggerInterceptor>,
    input_recorder: Arc<InputRecorder>,
    event_sender: SyncSender<(InputTrigger, bool)>,
) {
    let mut active_intercept_spec: Option<TriggerInterceptSpec> = None;
    let mut deferred_intercept_spec: Option<(TriggerInterceptSpec, u64)> = None;
    let mut last_applied_generation: u64 = 0;
    let rescan_interval = Duration::from_millis(DEVICE_RESCAN_INTERVAL_MS);
    let mut last_rescan = Instant::now();

    while !shutdown_flag.load(Ordering::Acquire) {
        let is_self_window_active = self_window_active_flag.load(Ordering::Acquire);
        let current_generation = trigger_interceptor.desired_generation();
        if current_generation != last_applied_generation {
            last_applied_generation = reconcile_intercept_request(
                &mut device_pool,
                &trigger_interceptor,
                &mut active_intercept_spec,
                &mut deferred_intercept_spec,
            );
        } else if let Some((pending_spec, pending_generation)) = deferred_intercept_spec
            && !is_self_window_active
            && !device_pool.has_any_mouse_button_physically_held_on_pointer()
        {
            deferred_intercept_spec = None;
            engage_pointer_grab(
                &mut device_pool,
                &trigger_interceptor,
                &mut active_intercept_spec,
                &mut deferred_intercept_spec,
                pending_spec,
                pending_generation,
            );
        }

        if should_run_device_rescan(last_rescan.elapsed(), rescan_interval) {
            device_pool.rescan_for_new_devices(active_intercept_spec, is_self_window_active);
            last_rescan = Instant::now();
        }

        if active_intercept_spec.is_some() && device_pool.has_any_deferred_pointer() {
            device_pool.try_grab_deferred_hotplugged_pointers(is_self_window_active);
        }

        let poll_context = EvdevPollContext {
            shared_state: &shared_state,
            self_window_active_flag: &self_window_active_flag,
            trigger_interceptor: &trigger_interceptor,
            input_recorder: &input_recorder,
            event_sender: &event_sender,
        };
        let processed_any_event = poll_all_devices(
            &mut device_pool,
            &poll_context,
            &mut active_intercept_spec,
            &mut last_applied_generation,
        );

        if processed_any_event {
            continue;
        }
        if device_pool.has_any_grabbed_pointer()
            || deferred_intercept_spec.is_some()
            || device_pool.has_any_deferred_pointer()
        {
            thread::sleep(Duration::from_micros(GRAB_IDLE_POLL_MICROS));
        } else {
            thread::sleep(Duration::from_millis(PASSIVE_IDLE_POLL_MS));
        }
    }

    device_pool.release_all_grabs();
    trigger_interceptor.report_applied_state(None, last_applied_generation, None);
}

fn should_run_device_rescan(
    elapsed_since_last_rescan: Duration,
    rescan_interval: Duration,
) -> bool {
    elapsed_since_last_rescan >= rescan_interval
}

fn reconcile_intercept_request(
    device_pool: &mut MonitoredDevicePool,
    trigger_interceptor: &TriggerInterceptor,
    active_intercept_spec: &mut Option<TriggerInterceptSpec>,
    deferred_intercept_spec: &mut Option<(TriggerInterceptSpec, u64)>,
) -> u64 {
    let (desired_spec, generation) = trigger_interceptor.desired_intercept_snapshot();
    *deferred_intercept_spec = None;
    if desired_spec != *active_intercept_spec {
        device_pool.reset_all_suppressed_holds();
    }

    let Some(requested_spec) = desired_spec else {
        device_pool.release_all_grabs();
        *active_intercept_spec = None;
        trigger_interceptor.report_applied_state(None, generation, None);
        return generation;
    };

    if device_pool.uinput_injector.is_none() {
        device_pool.release_all_grabs();
        *active_intercept_spec = None;
        trigger_interceptor.report_applied_state(
            None,
            generation,
            Some(
                "Cannot grab physical pointer without an active /dev/uinput injector.".to_string(),
            ),
        );
        return generation;
    }

    // Defer grab while any mouse button is physically held so release events still reach the compositor.
    if !device_pool.has_any_grabbed_pointer()
        && device_pool.has_any_mouse_button_physically_held_on_pointer()
    {
        *deferred_intercept_spec = Some((requested_spec, generation));
        device_pool.reset_all_suppressed_holds();
        trigger_interceptor.report_applied_state(None, generation, None);
        return generation;
    }

    engage_pointer_grab(
        device_pool,
        trigger_interceptor,
        active_intercept_spec,
        deferred_intercept_spec,
        requested_spec,
        generation,
    );
    generation
}

fn engage_pointer_grab(
    device_pool: &mut MonitoredDevicePool,
    trigger_interceptor: &TriggerInterceptor,
    active_intercept_spec: &mut Option<TriggerInterceptSpec>,
    deferred_intercept_spec: &mut Option<(TriggerInterceptSpec, u64)>,
    requested_spec: TriggerInterceptSpec,
    generation: u64,
) {
    let should_reset_suppressed_hold =
        !device_pool.has_any_grabbed_pointer() || *active_intercept_spec != Some(requested_spec);
    match device_pool.try_grab_all_pointers() {
        Ok(GrabPointersOutcome::Grabbed(_grabbed_count)) => {
            if should_reset_suppressed_hold {
                device_pool.reset_all_suppressed_holds();
            }
            *active_intercept_spec = Some(requested_spec);
            trigger_interceptor.report_applied_state(Some(requested_spec), generation, None);
        }
        Ok(GrabPointersOutcome::DeferredPendingButtonRelease) => {
            *deferred_intercept_spec = Some((requested_spec, generation));
            device_pool.reset_all_suppressed_holds();
            trigger_interceptor.report_applied_state(None, generation, None);
        }
        Ok(GrabPointersOutcome::NoPointersFound) => {
            *active_intercept_spec = None;
            device_pool.reset_all_suppressed_holds();
            trigger_interceptor.report_applied_state(
                None,
                generation,
                Some("No physical pointer device found in /dev/input to intercept.".to_string()),
            );
        }
        Err(grab_error) => {
            *active_intercept_spec = None;
            device_pool.reset_all_suppressed_holds();
            trigger_interceptor.report_applied_state(None, generation, Some(grab_error));
        }
    }
}

struct EvdevPollContext<'loop_ref> {
    shared_state: &'loop_ref SharedPhysicalInputState,
    self_window_active_flag: &'loop_ref AtomicBool,
    trigger_interceptor: &'loop_ref TriggerInterceptor,
    input_recorder: &'loop_ref InputRecorder,
    event_sender: &'loop_ref SyncSender<(InputTrigger, bool)>,
}

fn poll_all_devices(
    device_pool: &mut MonitoredDevicePool,
    poll_context: &EvdevPollContext<'_>,
    active_intercept_spec: &mut Option<TriggerInterceptSpec>,
    last_applied_generation: &mut u64,
) -> bool {
    let mut processed_any_event = false;
    let mut disconnected_indices = Vec::new();
    let mut forward_error_message: Option<String> = None;

    for (device_index, monitored) in device_pool.devices.iter_mut().enumerate() {
        let fetched_events = match drain_nonblocking_events(&mut monitored.device) {
            Ok(events) => events,
            Err(read_error) => {
                debug!(
                    "Disconnecting unreadable input device '{}': {read_error}",
                    monitored.device_name
                );
                disconnected_indices.push(device_index);
                continue;
            }
        };
        if fetched_events.is_empty() {
            continue;
        }
        processed_any_event = true;
        tap_evdev_batch(poll_context.input_recorder, &fetched_events);

        if monitored.is_grabbed
            && let Some(active_spec) = *active_intercept_spec
        {
            if let Err(forward_error) = process_grabbed_batch(
                &fetched_events,
                active_spec,
                device_pool.uinput_injector.as_deref(),
                poll_context.shared_state,
                poll_context.self_window_active_flag,
                monitored,
                poll_context.event_sender,
            ) {
                forward_error_message = Some(forward_error);
                break;
            }
        } else {
            process_passive_batch(
                &fetched_events,
                &mut monitored.pressed_triggers,
                poll_context.shared_state,
                poll_context.event_sender,
            );
        }
    }

    if let Some(error_detail) = forward_error_message {
        error!("Emergency ungrab after forwarding failure: {error_detail}");
        device_pool.release_all_grabs();
        *active_intercept_spec = None;
        *last_applied_generation = poll_context
            .trigger_interceptor
            .force_deactivate_on_error(error_detail);
    }

    if !disconnected_indices.is_empty() {
        device_pool.disconnect_devices_at_indices(
            disconnected_indices,
            poll_context.shared_state,
            poll_context.event_sender,
        );
    }

    processed_any_event
}

fn drain_nonblocking_events(device: &mut Device) -> io::Result<Vec<InputEvent>> {
    match device.fetch_events() {
        Ok(event_iterator) => Ok(event_iterator.collect()),
        Err(io_error) if io_error.kind() == io::ErrorKind::WouldBlock => Ok(Vec::new()),
        Err(io_error) => Err(io_error),
    }
}

fn process_passive_batch(
    events: &[InputEvent],
    device_pressed_triggers: &mut HashSet<InputTrigger>,
    shared_state: &SharedPhysicalInputState,
    event_sender: &SyncSender<(InputTrigger, bool)>,
) {
    for input_event in events {
        let EventSummary::Key(_, evdev_code, event_value) = input_event.destructure() else {
            continue;
        };
        let is_pressed = match event_value {
            KEY_STATE_PRESSED => true,
            KEY_STATE_RELEASED => false,
            _ => continue,
        };
        let Some(input_trigger) = evdev_to_trigger(evdev_code) else {
            continue;
        };
        record_device_trigger_transition(
            device_pressed_triggers,
            shared_state,
            event_sender,
            input_trigger,
            is_pressed,
        );
    }
}

fn build_initial_evdev_error(
    monitored_device_count: usize,
    permission_denied_count: usize,
) -> Option<String> {
    if monitored_device_count > 0 {
        return None;
    }
    if permission_denied_count > 0 {
        return Some(format!(
            "Permission denied reading {permission_denied_count} /dev/input/event* devices. Add your user to the 'input' group (see scripts/install_udev_rules.sh)."
        ));
    }
    Some("No physical keyboard or mouse devices were found under /dev/input/event*.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_virtual_clickforge_device_names_case_insensitively() {
        assert!(is_virtual_clickforge_device(VIRTUAL_DEVICE_NAME));
        assert!(is_virtual_clickforge_device("clickforge virtual input"));
        assert!(is_virtual_clickforge_device(
            "ClickForge Virtual Input Mouse"
        ));
        assert!(!is_virtual_clickforge_device("MX Ergo S Mouse"));
        assert!(!is_virtual_clickforge_device("Keychron K10 Pro"));
    }

    #[test]
    fn device_rescan_runs_on_schedule_independent_of_grab_state() {
        let rescan_interval = Duration::from_millis(DEVICE_RESCAN_INTERVAL_MS);
        assert!(!should_run_device_rescan(
            Duration::from_millis(DEVICE_RESCAN_INTERVAL_MS - 1),
            rescan_interval,
        ));
        assert!(should_run_device_rescan(rescan_interval, rescan_interval));
    }
}
