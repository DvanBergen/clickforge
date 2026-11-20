use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use clickforge_sdk::{InputTrigger, KeyCode};
use evdev::{AttributeSetRef, Device, KeyCode as EvdevKeyCode, RelativeAxisCode};
use tracing::{debug, info, warn};

use crate::linux::evdev_keymap::key_code_to_evdev;
use crate::linux::uinput_injector::UinputInjector;
use crate::models::runtime_contracts::TriggerInterceptSpec;

use super::is_virtual_clickforge_device;
use super::physical_state::{SharedPhysicalInputState, release_device_held_triggers};

const INPUT_DEVICES_DIRECTORY: &str = "/dev/input";
const MAX_MONITORED_INPUT_DEVICES: usize = 32;

const GRAB_DEFER_MOUSE_BUTTONS: [EvdevKeyCode; 8] = [
    EvdevKeyCode::BTN_LEFT,
    EvdevKeyCode::BTN_RIGHT,
    EvdevKeyCode::BTN_MIDDLE,
    EvdevKeyCode::BTN_SIDE,
    EvdevKeyCode::BTN_EXTRA,
    EvdevKeyCode::BTN_FORWARD,
    EvdevKeyCode::BTN_BACK,
    EvdevKeyCode::BTN_TASK,
];

const STANDARD_ALPHANUMERIC_KEYBOARD_KEYS: [EvdevKeyCode; 27] = [
    EvdevKeyCode::KEY_A,
    EvdevKeyCode::KEY_B,
    EvdevKeyCode::KEY_C,
    EvdevKeyCode::KEY_D,
    EvdevKeyCode::KEY_E,
    EvdevKeyCode::KEY_F,
    EvdevKeyCode::KEY_G,
    EvdevKeyCode::KEY_H,
    EvdevKeyCode::KEY_I,
    EvdevKeyCode::KEY_J,
    EvdevKeyCode::KEY_K,
    EvdevKeyCode::KEY_L,
    EvdevKeyCode::KEY_M,
    EvdevKeyCode::KEY_N,
    EvdevKeyCode::KEY_O,
    EvdevKeyCode::KEY_P,
    EvdevKeyCode::KEY_Q,
    EvdevKeyCode::KEY_R,
    EvdevKeyCode::KEY_S,
    EvdevKeyCode::KEY_T,
    EvdevKeyCode::KEY_U,
    EvdevKeyCode::KEY_V,
    EvdevKeyCode::KEY_W,
    EvdevKeyCode::KEY_X,
    EvdevKeyCode::KEY_Y,
    EvdevKeyCode::KEY_Z,
    EvdevKeyCode::KEY_ENTER,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HotplugGrabAction {
    KeepPassive,
    GrabImmediately,
    DeferGrabUntilButtonsReleased,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GrabPointersOutcome {
    Grabbed(usize),
    DeferredPendingButtonRelease,
    NoPointersFound,
}

pub(super) struct MonitoredInputDevice {
    pub(super) device_path: PathBuf,
    pub(super) device_name: String,
    pub(super) device: Device,
    pub(super) is_pointer: bool,
    pub(super) is_grabbed: bool,
    pub(super) is_grab_deferred: bool,
    pub(super) is_suppressed_trigger_held: bool,
    pub(super) pressed_triggers: HashSet<InputTrigger>,
}

pub(super) struct MonitoredDevicePool {
    pub(super) devices: Vec<MonitoredInputDevice>,
    pub(super) uinput_injector: Option<Arc<UinputInjector>>,
}

impl MonitoredDevicePool {
    pub(super) fn release_all_grabs(&mut self) {
        let mut released_any = false;
        for monitored in &mut self.devices {
            monitored.is_grab_deferred = false;
            monitored.is_suppressed_trigger_held = false;
            if !monitored.is_grabbed {
                continue;
            }
            if let Err(ungrab_error) = monitored.device.ungrab() {
                warn!(
                    "Failed releasing EVIOCGRAB on '{}': {ungrab_error}",
                    monitored.device_name
                );
            }
            monitored.is_grabbed = false;
            released_any = true;
        }
        if released_any && let Some(injector) = &self.uinput_injector {
            let _ = injector.release_forwarded_pressed();
        }
    }

    pub(super) fn reset_all_suppressed_holds(&mut self) {
        for monitored in &mut self.devices {
            monitored.is_suppressed_trigger_held = false;
        }
    }

    pub(super) fn has_any_grabbed_pointer(&self) -> bool {
        self.devices.iter().any(|monitored| monitored.is_grabbed)
    }

    pub(super) fn has_any_deferred_pointer(&self) -> bool {
        self.devices
            .iter()
            .any(|monitored| monitored.is_pointer && monitored.is_grab_deferred)
    }

    pub(super) fn has_any_mouse_button_physically_held_on_pointer(&self) -> bool {
        self.devices
            .iter()
            .filter(|monitored| monitored.is_pointer)
            .any(|monitored| device_has_any_mouse_button_held(&monitored.device))
    }

    pub(super) fn try_grab_all_pointers(&mut self) -> Result<GrabPointersOutcome, String> {
        let mut pointer_candidate_count: usize = 0;
        let mut grabbed_count: usize = 0;
        let mut deferred_count: usize = 0;
        let mut first_grab_failure: Option<String> = None;

        for monitored in &mut self.devices {
            if !monitored.is_pointer {
                continue;
            }
            pointer_candidate_count = pointer_candidate_count.saturating_add(1);
            if monitored.is_grabbed {
                grabbed_count = grabbed_count.saturating_add(1);
                continue;
            }
            if device_has_any_mouse_button_held(&monitored.device) {
                monitored.is_grab_deferred = true;
                deferred_count = deferred_count.saturating_add(1);
                continue;
            }
            match monitored.device.grab() {
                Ok(()) => {
                    monitored.is_grabbed = true;
                    monitored.is_grab_deferred = false;
                    monitored.is_suppressed_trigger_held = false;
                    grabbed_count = grabbed_count.saturating_add(1);
                }
                Err(grab_error) => {
                    let failure_detail = format!(
                        "Failed acquiring EVIOCGRAB on '{}': {grab_error}",
                        monitored.device_name
                    );
                    warn!("{failure_detail}");
                    if first_grab_failure.is_none() {
                        first_grab_failure = Some(failure_detail);
                    }
                }
            }
        }

        let grab_outcome = evaluate_pointer_grab_outcomes(
            pointer_candidate_count,
            grabbed_count,
            deferred_count,
            first_grab_failure,
        );
        if grab_outcome.is_err() {
            self.release_all_grabs();
        }
        grab_outcome
    }

    pub(super) fn try_grab_deferred_hotplugged_pointers(&mut self, is_self_window_active: bool) {
        if is_self_window_active || self.uinput_injector.is_none() {
            return;
        }
        for monitored in &mut self.devices {
            if !monitored.is_pointer || monitored.is_grabbed || !monitored.is_grab_deferred {
                continue;
            }
            if device_has_any_mouse_button_held(&monitored.device) {
                continue;
            }
            match monitored.device.grab() {
                Ok(()) => {
                    monitored.is_grabbed = true;
                    monitored.is_grab_deferred = false;
                    monitored.is_suppressed_trigger_held = false;
                    info!(
                        "Acquired deferred EVIOCGRAB on hotplugged pointer '{}'",
                        monitored.device_name
                    );
                }
                Err(grab_error) => {
                    monitored.is_grab_deferred = false;
                    warn!(
                        "Failed acquiring deferred EVIOCGRAB on '{}': {grab_error}",
                        monitored.device_name
                    );
                }
            }
        }
    }

    pub(super) fn rescan_for_new_devices(
        &mut self,
        active_intercept_spec: Option<TriggerInterceptSpec>,
        is_self_window_active: bool,
    ) {
        if self.devices.len() >= MAX_MONITORED_INPUT_DEVICES {
            return;
        }
        let existing_paths: HashSet<PathBuf> = self
            .devices
            .iter()
            .map(|monitored| monitored.device_path.clone())
            .collect();
        let (discovered_devices, _denied_count) = discover_physical_input_devices(&existing_paths);
        let has_active_intercept = active_intercept_spec.is_some();
        let has_uinput_injector = self.uinput_injector.is_some();

        for mut new_device in discovered_devices {
            if self.devices.len() >= MAX_MONITORED_INPUT_DEVICES {
                break;
            }
            info!(
                "Hotplugged physical input device: {} ({})",
                new_device.device_name,
                new_device.device_path.display()
            );
            let has_held_mouse_button =
                new_device.is_pointer && device_has_any_mouse_button_held(&new_device.device);
            let hotplug_action = decide_hotplug_grab_action(
                new_device.is_pointer,
                has_active_intercept,
                has_uinput_injector,
                is_self_window_active,
                has_held_mouse_button,
            );
            apply_hotplug_grab_action(&mut new_device, hotplug_action);
            self.devices.push(new_device);
        }
        self.devices.sort_by_key(|monitored| monitored.is_pointer);
    }

    pub(super) fn disconnect_devices_at_indices(
        &mut self,
        disconnected_indices: Vec<usize>,
        shared_state: &SharedPhysicalInputState,
        event_sender: &SyncSender<(InputTrigger, bool)>,
    ) {
        let mut did_disconnect_grabbed_pointer = false;
        for disconnected_index in disconnected_indices.into_iter().rev() {
            let mut removed = self.devices.remove(disconnected_index);
            release_device_held_triggers(&mut removed.pressed_triggers, shared_state, event_sender);
            if removed.is_grabbed {
                let _ = removed.device.ungrab();
                removed.is_grabbed = false;
                removed.is_suppressed_trigger_held = false;
                did_disconnect_grabbed_pointer = true;
            }
        }
        if did_disconnect_grabbed_pointer && let Some(injector) = &self.uinput_injector {
            let _ = injector.release_forwarded_pressed();
        }
    }
}

impl Drop for MonitoredDevicePool {
    fn drop(&mut self) {
        self.release_all_grabs();
    }
}

pub(super) fn discover_physical_input_devices(
    existing_paths: &HashSet<PathBuf>,
) -> (Vec<MonitoredInputDevice>, usize) {
    let Ok(directory_entries) = fs::read_dir(Path::new(INPUT_DEVICES_DIRECTORY)) else {
        return (Vec::new(), 0);
    };

    let mut candidate_paths: Vec<PathBuf> = directory_entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name_text| name_text.starts_with("event"))
        })
        .collect();
    candidate_paths.sort();

    let mut opened_devices = Vec::new();
    let mut permission_denied_count: usize = 0;

    for device_path in candidate_paths {
        if opened_devices.len() >= MAX_MONITORED_INPUT_DEVICES {
            break;
        }
        if existing_paths.contains(&device_path) {
            continue;
        }
        match Device::open(&device_path) {
            Ok(device) => {
                if let Some(monitored) = classify_and_prepare_device(device_path, device) {
                    opened_devices.push(monitored);
                }
            }
            Err(io_error) if io_error.kind() == io::ErrorKind::PermissionDenied => {
                permission_denied_count = permission_denied_count.saturating_add(1);
            }
            Err(_) => {}
        }
    }

    (opened_devices, permission_denied_count)
}

pub(super) fn capabilities_match_standalone_pointer(
    supported_axes: Option<&AttributeSetRef<RelativeAxisCode>>,
    supported_keys: Option<&AttributeSetRef<EvdevKeyCode>>,
) -> bool {
    let has_relative_xy = supported_axes.is_some_and(|axes| {
        axes.contains(RelativeAxisCode::REL_X) && axes.contains(RelativeAxisCode::REL_Y)
    });
    let Some(keys) = supported_keys else {
        return false;
    };
    if !has_relative_xy || !keys.contains(EvdevKeyCode::BTN_LEFT) {
        return false;
    }
    let has_full_alphanumeric_keyboard = STANDARD_ALPHANUMERIC_KEYBOARD_KEYS
        .iter()
        .all(|keyboard_key| keys.contains(*keyboard_key));
    !has_full_alphanumeric_keyboard
}

pub(super) fn has_any_pressed_mouse_button(key_state: &AttributeSetRef<EvdevKeyCode>) -> bool {
    GRAB_DEFER_MOUSE_BUTTONS
        .iter()
        .any(|mouse_button_code| key_state.contains(*mouse_button_code))
}

pub(super) fn decide_hotplug_grab_action(
    is_pointer: bool,
    has_active_intercept: bool,
    has_uinput_injector: bool,
    is_self_window_active: bool,
    has_held_mouse_button: bool,
) -> HotplugGrabAction {
    if !is_pointer || !has_active_intercept || !has_uinput_injector {
        return HotplugGrabAction::KeepPassive;
    }
    if is_self_window_active || has_held_mouse_button {
        return HotplugGrabAction::DeferGrabUntilButtonsReleased;
    }
    HotplugGrabAction::GrabImmediately
}

pub(super) fn evaluate_pointer_grab_outcomes(
    pointer_candidate_count: usize,
    grabbed_count: usize,
    deferred_count: usize,
    first_grab_failure: Option<String>,
) -> Result<GrabPointersOutcome, String> {
    if grabbed_count > 0 {
        return Ok(GrabPointersOutcome::Grabbed(grabbed_count));
    }
    if deferred_count > 0 {
        return Ok(GrabPointersOutcome::DeferredPendingButtonRelease);
    }
    if pointer_candidate_count == 0 {
        return Ok(GrabPointersOutcome::NoPointersFound);
    }
    Err(first_grab_failure.unwrap_or_else(|| {
        "Failed acquiring EVIOCGRAB on all physical pointer devices.".to_string()
    }))
}

fn apply_hotplug_grab_action(
    new_device: &mut MonitoredInputDevice,
    hotplug_action: HotplugGrabAction,
) {
    match hotplug_action {
        HotplugGrabAction::KeepPassive => {}
        HotplugGrabAction::DeferGrabUntilButtonsReleased => {
            new_device.is_grab_deferred = true;
        }
        HotplugGrabAction::GrabImmediately => match new_device.device.grab() {
            Ok(()) => {
                new_device.is_grabbed = true;
                new_device.is_grab_deferred = false;
                new_device.is_suppressed_trigger_held = false;
            }
            Err(grab_error) => {
                warn!(
                    "Failed acquiring EVIOCGRAB on hotplugged pointer '{}': {grab_error}",
                    new_device.device_name
                );
            }
        },
    }
}

fn classify_and_prepare_device(
    device_path: PathBuf,
    device: Device,
) -> Option<MonitoredInputDevice> {
    let device_name = device.name().unwrap_or("Unknown Input Device").to_string();
    if is_virtual_clickforge_device(&device_name) {
        debug!(
            "Skipping virtual ClickForge device '{}' at {} to prevent feedback loops",
            device_name,
            device_path.display()
        );
        return None;
    }

    let is_pointer = device_is_physical_pointer(&device);
    let is_keyboard = device_is_physical_keyboard(&device);
    if !is_pointer && !is_keyboard {
        return None;
    }

    if let Err(nonblock_error) = device.set_nonblocking(true) {
        warn!(
            "Could not set O_NONBLOCK on '{}': {nonblock_error}",
            device_name
        );
        return None;
    }

    Some(MonitoredInputDevice {
        device_path,
        device_name,
        device,
        is_pointer,
        is_grabbed: false,
        is_grab_deferred: false,
        is_suppressed_trigger_held: false,
        pressed_triggers: HashSet::new(),
    })
}

fn device_is_physical_pointer(device: &Device) -> bool {
    capabilities_match_standalone_pointer(device.supported_relative_axes(), device.supported_keys())
}

fn device_is_physical_keyboard(device: &Device) -> bool {
    let Some(supported_keys) = device.supported_keys() else {
        return false;
    };
    KeyCode::all_keys()
        .iter()
        .any(|key_code| supported_keys.contains(key_code_to_evdev(*key_code)))
}

fn device_has_any_mouse_button_held(device: &Device) -> bool {
    device
        .get_key_state()
        .is_ok_and(|key_state| has_any_pressed_mouse_button(&key_state))
}

#[cfg(test)]
mod tests {
    use evdev::AttributeSet;

    use super::*;

    #[test]
    fn standalone_pointer_filter_accepts_mice_and_excludes_combo_keyboard_pointers() {
        let mut mouse_axes = AttributeSet::<RelativeAxisCode>::new();
        mouse_axes.insert(RelativeAxisCode::REL_X);
        mouse_axes.insert(RelativeAxisCode::REL_Y);

        let mut mouse_keys = AttributeSet::<EvdevKeyCode>::new();
        mouse_keys.insert(EvdevKeyCode::BTN_LEFT);
        mouse_keys.insert(EvdevKeyCode::BTN_RIGHT);
        mouse_keys.insert(EvdevKeyCode::BTN_SIDE);
        assert!(capabilities_match_standalone_pointer(
            Some(&mouse_axes),
            Some(&mouse_keys),
        ));

        // Combo QMK/Unifying node advertising full alphanumeric keyboard + mouse must be excluded.
        let mut combo_keys = mouse_keys.clone();
        for keyboard_key in STANDARD_ALPHANUMERIC_KEYBOARD_KEYS {
            combo_keys.insert(keyboard_key);
        }
        assert!(!capabilities_match_standalone_pointer(
            Some(&mouse_axes),
            Some(&combo_keys),
        ));

        // Keyboard-only device without relative XY axes is excluded.
        assert!(!capabilities_match_standalone_pointer(
            None,
            Some(&combo_keys)
        ));
    }

    #[test]
    fn mouse_button_hold_detector_checks_all_mouse_buttons_not_only_left() {
        let empty_state = AttributeSet::<EvdevKeyCode>::new();
        assert!(!has_any_pressed_mouse_button(&empty_state));

        let mut keyboard_only_state = AttributeSet::<EvdevKeyCode>::new();
        keyboard_only_state.insert(EvdevKeyCode::KEY_LEFTSHIFT);
        assert!(!has_any_pressed_mouse_button(&keyboard_only_state));

        for button_code in [
            EvdevKeyCode::BTN_LEFT,
            EvdevKeyCode::BTN_RIGHT,
            EvdevKeyCode::BTN_MIDDLE,
            EvdevKeyCode::BTN_SIDE,
            EvdevKeyCode::BTN_EXTRA,
        ] {
            let mut held_state = AttributeSet::<EvdevKeyCode>::new();
            held_state.insert(button_code);
            assert!(
                has_any_pressed_mouse_button(&held_state),
                "expected defer for {button_code:?}"
            );
        }
    }

    #[test]
    fn multi_pointer_grab_succeeds_when_at_least_one_pointer_grabs_and_fails_on_zero() {
        // Primary mouse succeeds, secondary virtual mouse returns EBUSY -> Grabbed(1).
        assert_eq!(
            evaluate_pointer_grab_outcomes(2, 1, 0, Some("secondary EBUSY".to_string())),
            Ok(GrabPointersOutcome::Grabbed(1))
        );
        // Zero pointers present -> NoPointersFound so caller reports no pointer found.
        assert_eq!(
            evaluate_pointer_grab_outcomes(0, 0, 0, None),
            Ok(GrabPointersOutcome::NoPointersFound)
        );
        // Pointer deferred because a button was pressed mid-grab -> DeferredPendingButtonRelease.
        assert_eq!(
            evaluate_pointer_grab_outcomes(1, 0, 1, None),
            Ok(GrabPointersOutcome::DeferredPendingButtonRelease)
        );
        // All candidate pointers failed -> Err(first failure detail).
        assert_eq!(
            evaluate_pointer_grab_outcomes(2, 0, 0, Some("primary EBUSY".to_string())),
            Err("primary EBUSY".to_string())
        );
    }

    #[test]
    fn hotplug_grab_action_keeps_keyboards_passive_and_defers_pointers_with_held_buttons() {
        assert_eq!(
            decide_hotplug_grab_action(false, true, true, false, false),
            HotplugGrabAction::KeepPassive
        );
        assert_eq!(
            decide_hotplug_grab_action(true, false, true, false, false),
            HotplugGrabAction::KeepPassive
        );
        assert_eq!(
            decide_hotplug_grab_action(true, true, false, false, false),
            HotplugGrabAction::KeepPassive
        );
        assert_eq!(
            decide_hotplug_grab_action(true, true, true, false, true),
            HotplugGrabAction::DeferGrabUntilButtonsReleased
        );
        assert_eq!(
            decide_hotplug_grab_action(true, true, true, true, false),
            HotplugGrabAction::DeferGrabUntilButtonsReleased
        );
        assert_eq!(
            decide_hotplug_grab_action(true, true, true, false, false),
            HotplugGrabAction::GrabImmediately
        );
    }
}
