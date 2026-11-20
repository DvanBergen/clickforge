use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clickforge_sdk::InputTrigger;

use crate::engine::block_interpreter::{
    BlockControlFlow, InterpreterState, MIN_LOOP_YIELD_MICROS, ProgramStopReason,
};
use crate::models::{PhysicalInputReader, StatementBlock};

/// Tracks physical rising edges for `OnInputToggle` across both idle polling and wait slices.
pub(super) struct ToggleEdgeMonitor<'run> {
    physical_input: Arc<dyn PhysicalInputReader>,
    trigger_input: InputTrigger,
    additional_held_inputs: &'run [InputTrigger],
    was_trigger_pressed: Cell<bool>,
    did_latch_toggle_off: Cell<bool>,
}

impl<'run> ToggleEdgeMonitor<'run> {
    pub(super) fn new(
        physical_input: Arc<dyn PhysicalInputReader>,
        trigger_input: InputTrigger,
        additional_held_inputs: &'run [InputTrigger],
        initial_pressed: bool,
    ) -> Self {
        Self {
            physical_input,
            trigger_input,
            additional_held_inputs,
            was_trigger_pressed: Cell::new(initial_pressed),
            did_latch_toggle_off: Cell::new(false),
        }
    }

    /// Samples physical state and returns `true` only on a `released -> pressed` transition.
    pub(super) fn poll_rising_edge(&self) -> bool {
        let is_trigger_pressed = are_all_inputs_pressed(
            self.physical_input.as_ref(),
            self.trigger_input,
            self.additional_held_inputs,
        );
        let was_pressed = self.was_trigger_pressed.replace(is_trigger_pressed);
        is_trigger_pressed && !was_pressed
    }

    /// Polls for a rising-edge toggle-OFF tap while a toggled body is running, latching it.
    pub(super) fn poll_toggle_off(&self) -> bool {
        if self.did_latch_toggle_off.get() {
            return true;
        }
        if self.poll_rising_edge() {
            self.did_latch_toggle_off.set(true);
            return true;
        }
        false
    }

    pub(super) fn is_toggle_off_latched(&self) -> bool {
        self.did_latch_toggle_off.get()
    }

    pub(super) fn clear_latched_toggle_off(&self) {
        self.did_latch_toggle_off.set(false);
    }

    pub(super) fn take_latched_toggle_off(&self) -> bool {
        self.did_latch_toggle_off.replace(false)
    }
}

pub(super) fn are_all_inputs_pressed(
    physical_input: &dyn PhysicalInputReader,
    trigger_input: InputTrigger,
    additional_held_inputs: &[InputTrigger],
) -> bool {
    if !physical_input.is_trigger_pressed(trigger_input) {
        return false;
    }
    additional_held_inputs
        .iter()
        .all(|required_input| physical_input.is_trigger_pressed(*required_input))
}

pub(super) fn run_while_input_held(
    state: &mut InterpreterState<'_>,
    trigger_input: InputTrigger,
    additional_held_inputs: &[InputTrigger],
    statements: &[StatementBlock],
) -> Result<ProgramStopReason, String> {
    while !state.is_aborted() {
        if !are_all_inputs_pressed(
            state.physical_input.as_ref(),
            trigger_input,
            additional_held_inputs,
        ) {
            state.set_active_block(None);
            state.wait_idle_slice();
            continue;
        }
        let iteration_started_at = Instant::now();
        match state.run_statement_slice(statements)? {
            BlockControlFlow::Continue => enforce_min_loop_yield(iteration_started_at),
            BlockControlFlow::BreakLoop | BlockControlFlow::ToggleDeactivated => {
                state.set_active_block(None);
                state.wait_idle_slice();
            }
            BlockControlFlow::StopScript => return Ok(ProgramStopReason::StoppedByBlock),
            BlockControlFlow::Aborted => return Ok(ProgramStopReason::Aborted),
        }
    }
    Ok(ProgramStopReason::Aborted)
}

pub(super) fn run_on_input_toggle<'run>(
    state: &mut InterpreterState<'run>,
    trigger_input: InputTrigger,
    additional_held_inputs: &'run [InputTrigger],
    statements: &[StatementBlock],
) -> Result<ProgramStopReason, String> {
    let initial_pressed = are_all_inputs_pressed(
        state.physical_input.as_ref(),
        trigger_input,
        additional_held_inputs,
    );
    state.toggle_monitor = Some(ToggleEdgeMonitor::new(
        Arc::clone(&state.physical_input),
        trigger_input,
        additional_held_inputs,
        initial_pressed,
    ));
    let mut is_toggle_active = false;

    while !state.is_aborted() {
        let did_trigger_rise = state
            .toggle_monitor
            .as_ref()
            .is_some_and(ToggleEdgeMonitor::poll_rising_edge);
        if did_trigger_rise {
            is_toggle_active = !is_toggle_active;
            if !is_toggle_active {
                state.set_active_block(None);
                let _ = state.input_sink.release_all_pressed();
            }
        }

        if !is_toggle_active {
            state.set_active_block(None);
            state.wait_idle_slice();
            continue;
        }

        if let Some(monitor) = state.toggle_monitor.as_ref() {
            monitor.clear_latched_toggle_off();
        }
        let iteration_started_at = Instant::now();
        match state.run_statement_slice(statements)? {
            BlockControlFlow::Continue => {
                let did_latch_off = state
                    .toggle_monitor
                    .as_ref()
                    .is_some_and(ToggleEdgeMonitor::take_latched_toggle_off);
                if did_latch_off {
                    is_toggle_active = false;
                    state.set_active_block(None);
                    let _ = state.input_sink.release_all_pressed();
                } else {
                    enforce_min_loop_yield(iteration_started_at);
                }
            }
            BlockControlFlow::BreakLoop | BlockControlFlow::ToggleDeactivated => {
                if let Some(monitor) = state.toggle_monitor.as_ref() {
                    monitor.clear_latched_toggle_off();
                }
                is_toggle_active = false;
                state.set_active_block(None);
                let _ = state.input_sink.release_all_pressed();
            }
            BlockControlFlow::StopScript => return Ok(ProgramStopReason::StoppedByBlock),
            BlockControlFlow::Aborted => return Ok(ProgramStopReason::Aborted),
        }
    }
    Ok(ProgramStopReason::Aborted)
}

pub(super) fn run_on_input_pressed(
    state: &mut InterpreterState<'_>,
    trigger_input: InputTrigger,
    additional_held_inputs: &[InputTrigger],
    statements: &[StatementBlock],
) -> Result<ProgramStopReason, String> {
    let mut was_trigger_pressed = are_all_inputs_pressed(
        state.physical_input.as_ref(),
        trigger_input,
        additional_held_inputs,
    );

    while !state.is_aborted() {
        let is_trigger_pressed = are_all_inputs_pressed(
            state.physical_input.as_ref(),
            trigger_input,
            additional_held_inputs,
        );
        if !is_trigger_pressed || was_trigger_pressed {
            was_trigger_pressed = is_trigger_pressed;
            state.set_active_block(None);
            state.wait_idle_slice();
            continue;
        }
        was_trigger_pressed = true;
        match state.run_statement_slice(statements)? {
            BlockControlFlow::Continue
            | BlockControlFlow::BreakLoop
            | BlockControlFlow::ToggleDeactivated => {
                state.set_active_block(None);
            }
            BlockControlFlow::StopScript => return Ok(ProgramStopReason::StoppedByBlock),
            BlockControlFlow::Aborted => return Ok(ProgramStopReason::Aborted),
        }
    }
    Ok(ProgramStopReason::Aborted)
}

pub(super) fn run_loop_while_active(
    state: &mut InterpreterState<'_>,
    statements: &[StatementBlock],
) -> Result<ProgramStopReason, String> {
    while !state.is_aborted() {
        let iteration_started_at = Instant::now();
        match state.run_statement_slice(statements)? {
            BlockControlFlow::Continue => enforce_min_loop_yield(iteration_started_at),
            BlockControlFlow::BreakLoop | BlockControlFlow::StopScript => {
                return Ok(ProgramStopReason::StoppedByBlock);
            }
            BlockControlFlow::ToggleDeactivated | BlockControlFlow::Aborted => {
                return Ok(ProgramStopReason::Aborted);
            }
        }
    }
    Ok(ProgramStopReason::Aborted)
}

pub(super) fn enforce_min_loop_yield(iteration_started_at: Instant) {
    let minimum_duration = Duration::from_micros(MIN_LOOP_YIELD_MICROS);
    let elapsed_duration = iteration_started_at.elapsed();
    if elapsed_duration < minimum_duration {
        std::thread::sleep(minimum_duration.saturating_sub(elapsed_duration));
    }
}
