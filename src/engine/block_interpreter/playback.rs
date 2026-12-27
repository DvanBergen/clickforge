use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use clickforge_sdk::{
    HOLD_MODIFIER_SETTLE_MS, InputTrigger, KeyCode, MouseButton, POINTER_WARP_SETTLE_MS,
    RecordedInputAction, RecordedInputEvent, validate_playback_speed, validate_recorded_events,
    validate_screen_coords,
};

use crate::engine::timing::{
    INTERRUPT_POLL_SLICE_MS, perform_mouse_click_on_sink, wait_interruptible_ms,
};
use crate::models::{InputSink, RecordedClip, lookup_recorded_clip};

/// Moves the pointer to `(x_px, y_px)`, settles briefly, and clicks `mouse_button`.
pub(super) fn execute_mouse_click_at(
    input_sink: &dyn InputSink,
    mouse_button: MouseButton,
    x_px: i32,
    y_px: i32,
    hold_duration_ms: u64,
    abort_flag: &AtomicBool,
) -> Result<bool, String> {
    validate_screen_coords(x_px, y_px).map_err(|error| error.to_string())?;
    if abort_flag.load(Ordering::Acquire) {
        return Ok(false);
    }
    input_sink
        .mouse_move_absolute(x_px, y_px)
        .map_err(|input_error| input_error.to_string())?;
    let check_abort = || abort_flag.load(Ordering::SeqCst);
    if !wait_interruptible_ms(POINTER_WARP_SETTLE_MS, &check_abort) {
        return Ok(false);
    }
    perform_mouse_click_on_sink(input_sink, mouse_button, hold_duration_ms, &check_abort)
}

/// Holds `hold_input`, moves and clicks `mouse_button` at `(x_px, y_px)`, and always releases `hold_input`.
pub(super) fn execute_hold_input_and_click_at(
    input_sink: &dyn InputSink,
    hold_input: InputTrigger,
    mouse_button: MouseButton,
    x_px: i32,
    y_px: i32,
    hold_duration_ms: u64,
    abort_flag: &AtomicBool,
) -> Result<bool, String> {
    validate_screen_coords(x_px, y_px).map_err(|error| error.to_string())?;
    if abort_flag.load(Ordering::Acquire) {
        return Ok(false);
    }
    press_trigger_on_sink(input_sink, hold_input)?;
    let check_abort = || abort_flag.load(Ordering::SeqCst);
    let body_outcome = (|| -> Result<bool, String> {
        if !wait_interruptible_ms(HOLD_MODIFIER_SETTLE_MS, &check_abort) {
            return Ok(false);
        }
        let completed_click = execute_mouse_click_at(
            input_sink,
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
            abort_flag,
        )?;
        if !completed_click {
            return Ok(false);
        }
        Ok(wait_interruptible_ms(HOLD_MODIFIER_SETTLE_MS, &check_abort))
    })();
    let release_outcome = release_trigger_on_sink(input_sink, hold_input);
    let completed = body_outcome?;
    release_outcome?;
    Ok(completed)
}

/// Replays a saved `RecordedClip` using target-deadline scheduling with guaranteed input release.
pub(super) fn execute_play_recording(
    input_sink: &dyn InputSink,
    recordings: &[RecordedClip],
    recording_id: &str,
    cached_name: &str,
    speed_multiplier: f64,
    abort_flag: &AtomicBool,
    on_action: &mut dyn FnMut(),
) -> Result<bool, String> {
    validate_playback_speed(speed_multiplier).map_err(|error| error.to_string())?;
    let Some(clip) = lookup_recorded_clip(recordings, recording_id) else {
        let label = if cached_name.trim().is_empty() {
            recording_id
        } else {
            cached_name
        };
        return Err(format!(
            "Recording clip '{label}' ({recording_id}) was not found."
        ));
    };
    validate_recorded_events(&clip.events).map_err(|error| error.to_string())?;
    replay_events_on_sink(
        input_sink,
        &clip.events,
        speed_multiplier,
        abort_flag,
        on_action,
    )
}

pub(super) fn replay_events_on_sink(
    input_sink: &dyn InputSink,
    events: &[RecordedInputEvent],
    speed_multiplier: f64,
    abort_flag: &AtomicBool,
    on_action: &mut dyn FnMut(),
) -> Result<bool, String> {
    if events.is_empty() {
        return Ok(true);
    }
    let started_at = Instant::now();
    let mut pressed_keys: Vec<KeyCode> = Vec::new();
    let mut pressed_buttons: Vec<MouseButton> = Vec::new();
    let mut completed = true;
    let mut replay_error: Option<String> = None;

    for event in events {
        let scaled_us = ((event.at_us as f64) / speed_multiplier).round().max(0.0) as u64;
        let target_elapsed = Duration::from_micros(scaled_us);
        if !sleep_until_deadline_or_abort(started_at, target_elapsed, abort_flag) {
            completed = false;
            break;
        }
        if abort_flag.load(Ordering::Acquire) {
            completed = false;
            break;
        }
        if let Err(error_message) = emit_recorded_action_on_sink(
            input_sink,
            event.action,
            &mut pressed_keys,
            &mut pressed_buttons,
        ) {
            replay_error = Some(error_message);
            break;
        }
        on_action();
    }

    for button in pressed_buttons.iter().rev() {
        let _ = input_sink.mouse_up(*button);
    }
    for key in pressed_keys.iter().rev() {
        let _ = input_sink.key_up(*key);
    }
    if let Some(error_message) = replay_error {
        return Err(error_message);
    }
    Ok(completed)
}

fn sleep_until_deadline_or_abort(
    started_at: Instant,
    target_elapsed: Duration,
    abort_flag: &AtomicBool,
) -> bool {
    loop {
        let elapsed = started_at.elapsed();
        if elapsed >= target_elapsed {
            return true;
        }
        let remaining = target_elapsed.saturating_sub(elapsed);
        let slice = remaining.min(Duration::from_millis(INTERRUPT_POLL_SLICE_MS));
        std::thread::sleep(slice);
        if abort_flag.load(Ordering::Acquire) {
            return false;
        }
    }
}

fn emit_recorded_action_on_sink(
    input_sink: &dyn InputSink,
    action: RecordedInputAction,
    pressed_keys: &mut Vec<KeyCode>,
    pressed_buttons: &mut Vec<MouseButton>,
) -> Result<(), String> {
    match action {
        RecordedInputAction::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => input_sink
            .mouse_move_relative(delta_x_px, delta_y_px)
            .map_err(|error| error.to_string()),
        RecordedInputAction::MouseMoveAbsolute { x_px, y_px } => input_sink
            .mouse_move_absolute(x_px, y_px)
            .map_err(|error| error.to_string()),
        RecordedInputAction::MouseDown { mouse_button } => {
            input_sink
                .mouse_down(mouse_button)
                .map_err(|error| error.to_string())?;
            if !pressed_buttons.contains(&mouse_button) {
                pressed_buttons.push(mouse_button);
            }
            Ok(())
        }
        RecordedInputAction::MouseUp { mouse_button } => {
            input_sink
                .mouse_up(mouse_button)
                .map_err(|error| error.to_string())?;
            pressed_buttons.retain(|held| *held != mouse_button);
            Ok(())
        }
        RecordedInputAction::MouseScroll { vertical_steps } => input_sink
            .mouse_scroll(vertical_steps)
            .map_err(|error| error.to_string()),
        RecordedInputAction::KeyDown { key_code } => {
            input_sink
                .key_down(key_code)
                .map_err(|error| error.to_string())?;
            if !pressed_keys.contains(&key_code) {
                pressed_keys.push(key_code);
            }
            Ok(())
        }
        RecordedInputAction::KeyUp { key_code } => {
            input_sink
                .key_up(key_code)
                .map_err(|error| error.to_string())?;
            pressed_keys.retain(|held| *held != key_code);
            Ok(())
        }
    }
}

fn press_trigger_on_sink(input_sink: &dyn InputSink, trigger: InputTrigger) -> Result<(), String> {
    match trigger {
        InputTrigger::Mouse(button) => input_sink
            .mouse_down(button)
            .map_err(|error| error.to_string()),
        InputTrigger::Key(key) => input_sink.key_down(key).map_err(|error| error.to_string()),
    }
}

fn release_trigger_on_sink(
    input_sink: &dyn InputSink,
    trigger: InputTrigger,
) -> Result<(), String> {
    match trigger {
        InputTrigger::Mouse(button) => input_sink
            .mouse_up(button)
            .map_err(|error| error.to_string()),
        InputTrigger::Key(key) => input_sink.key_up(key).map_err(|error| error.to_string()),
    }
}

pub(super) fn execute_mouse_hold_while_pressed(
    input_sink: &dyn InputSink,
    physical_input: &dyn crate::models::PhysicalInputReader,
    mouse_button: MouseButton,
    watch_input: InputTrigger,
    abort_flag: &AtomicBool,
    on_action: &mut dyn FnMut(),
) -> Result<bool, String> {
    if abort_flag.load(Ordering::Acquire) {
        return Ok(false);
    }
    if !physical_input.is_trigger_pressed(watch_input) {
        return Ok(true);
    }
    input_sink
        .mouse_down(mouse_button)
        .map_err(|input_error| input_error.to_string())?;
    on_action();

    while !abort_flag.load(Ordering::Acquire) && physical_input.is_trigger_pressed(watch_input) {
        std::thread::sleep(Duration::from_millis(INTERRUPT_POLL_SLICE_MS));
    }

    input_sink
        .mouse_up(mouse_button)
        .map_err(|input_error| input_error.to_string())?;
    Ok(!abort_flag.load(Ordering::Acquire))
}

#[cfg(test)]
#[path = "playback_tests.rs"]
mod tests;
