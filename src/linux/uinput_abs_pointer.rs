use std::sync::Mutex;
use std::time::{Duration, Instant};

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AbsoluteAxisEvent, AttributeSet, KeyCode as EvdevKeyCode,
    UinputAbsSetup,
};

use crate::linux::screen_picker::{ScreenBounds, detect_screen_bounds};
use crate::models::runtime_contracts::InputError;

/// Distinct kernel name for ClickForge's dedicated absolute-coordinate virtual pointer.
///
/// Kept separate from the relative mouse device so `libinput` treats `ABS_X`/`ABS_Y` cleanly
/// as an absolute tablet-style pointer mapped across the full compositor layout.
/// Contains `ClickForge Virtual Input` so `is_virtual_clickforge_device` filters it out automatically.
pub const VIRTUAL_ABS_POINTER_NAME: &str = "ClickForge Virtual Input Abs";

/// Logical coordinate range exposed by `ABS_X` and `ABS_Y`.
pub const ABS_AXIS_MAX: i32 = 65_535;

const BOUNDS_CACHE_TTL_MS: u64 = 2_000;

struct AbsPointerState {
    virtual_device: VirtualDevice,
    cached_bounds: ScreenBounds,
    bounds_refreshed_at: Instant,
}

/// Persistent `/dev/uinput` absolute pointer device (`ABS_X`/`ABS_Y`, no `REL_*` axes).
pub struct UinputAbsPointer {
    state: Mutex<AbsPointerState>,
}

impl UinputAbsPointer {
    /// Creates and registers the dedicated absolute pointer virtual device on `/dev/uinput`.
    pub fn new() -> Result<Self, InputError> {
        let mut supported_keys = AttributeSet::<EvdevKeyCode>::new();
        supported_keys.insert(EvdevKeyCode::BTN_LEFT);
        supported_keys.insert(EvdevKeyCode::BTN_RIGHT);
        supported_keys.insert(EvdevKeyCode::BTN_MIDDLE);
        supported_keys.insert(EvdevKeyCode::BTN_SIDE);
        supported_keys.insert(EvdevKeyCode::BTN_EXTRA);

        let abs_info = AbsInfo::new(0, 0, ABS_AXIS_MAX, 0, 0, 0);
        let abs_x = UinputAbsSetup::new(AbsoluteAxisCode::ABS_X, abs_info);
        let abs_y = UinputAbsSetup::new(AbsoluteAxisCode::ABS_Y, abs_info);

        let builder =
            VirtualDevice::builder().map_err(|io_error| InputError::DeviceUnavailable {
                detail: format!("Could not open /dev/uinput for absolute pointer: {io_error}"),
            })?;
        let virtual_device = builder
            .name(VIRTUAL_ABS_POINTER_NAME)
            .with_keys(&supported_keys)
            .map_err(map_abs_setup_error)?
            .with_absolute_axis(&abs_x)
            .map_err(map_abs_setup_error)?
            .with_absolute_axis(&abs_y)
            .map_err(map_abs_setup_error)?
            .build()
            .map_err(map_abs_setup_error)?;

        Ok(Self {
            state: Mutex::new(AbsPointerState {
                virtual_device,
                cached_bounds: detect_screen_bounds(),
                bounds_refreshed_at: Instant::now(),
            }),
        })
    }

    /// Warps the compositor seat pointer to absolute logical screen coordinate `(x_px, y_px)`.
    pub fn move_to(&self, x_px: i32, y_px: i32) -> Result<(), InputError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.bounds_refreshed_at.elapsed() >= Duration::from_millis(BOUNDS_CACHE_TTL_MS) {
            guard.cached_bounds = detect_screen_bounds();
            guard.bounds_refreshed_at = Instant::now();
        }
        let (abs_x, abs_y) = guard
            .cached_bounds
            .normalize_to_abs(x_px, y_px, ABS_AXIS_MAX);
        let events = [
            *AbsoluteAxisEvent::new(AbsoluteAxisCode::ABS_X, abs_x),
            *AbsoluteAxisEvent::new(AbsoluteAxisCode::ABS_Y, abs_y),
        ];
        guard
            .virtual_device
            .emit(&events)
            .map_err(|io_error| InputError::InjectionFailed {
                detail: format!(
                    "Failed emitting absolute pointer move ({x_px}, {y_px}): {io_error}"
                ),
            })
    }
}

fn map_abs_setup_error(io_error: std::io::Error) -> InputError {
    InputError::DeviceUnavailable {
        detail: format!("Could not configure absolute virtual pointer: {io_error}"),
    }
}
