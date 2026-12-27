//! Dry-run rhythm and cadence simulator for the Visual Blocks canvas (U2).
//!
//! Walks a `VisualProgram` the same way `engine::block_interpreter` does, but on a virtual
//! clock with a seeded RNG. Nothing here sleeps, touches `/dev/uinput`, or reads real input.

use std::collections::HashMap;

use clickforge_sdk::{
    GaussianRangeMs, HOLD_MODIFIER_SETTLE_MS, InputTrigger, MouseButton, POINTER_WARP_SETTLE_MS,
    RecordedInputAction,
};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

use crate::engine::block_interpreter::MIN_LOOP_YIELD_MICROS;
use crate::engine::timing::TYPE_TEXT_KEY_HOLD_MS;
use crate::models::{
    BlockId, ConditionExpr, CustomBlockDefinition, MAX_CUSTOM_BLOCK_CALL_DEPTH, RecordedClip,
    StatementBlock, StatementKind, TriggerBlock, VisualProgram, lookup_custom_block,
    lookup_recorded_clip,
};

#[cfg(test)]
pub use super::rhythm_timeline::compute_program_signature;
pub use super::rhythm_timeline::{
    BeatCategory, RhythmSimulationTimeline, SimulatedBeatEvent,
    compute_program_signature_with_recordings,
};

/// Length of the rolling preview window.
pub const SIMULATION_WINDOW_MS: f64 = 2_000.0;
/// Maximum number of beats kept in one timeline.
pub const MAX_SIMULATED_BEATS: usize = 256;
/// Maximum number of statement executions and loop passes per simulation.
pub const MAX_SIMULATION_STEPS: usize = 2_048;
/// Maximum iterations expanded for one `RepeatCount` block.
pub const MAX_REPEAT_EXPANSION: u32 = 256;
/// Maximum iterations expanded for one `WhileCondition` block.
pub const MAX_WHILE_ITERATIONS: usize = 64;
/// Maximum distinct script variables tracked by the simulation.
pub const MAX_SIMULATED_VARIABLES: usize = 32;

const LOOP_YIELD_MS: f64 = MIN_LOOP_YIELD_MICROS as f64 / 1_000.0;
const MIN_ELAPSED_MS: f64 = 1.0;
const CHANCE_PERCENT_RANGE_MAX: f64 = 100.0;

/// Simulates `program` over the rolling window with a deterministic seeded RNG.
#[cfg(test)]
pub fn simulate_rhythm(
    program: &VisualProgram,
    custom_blocks: &[CustomBlockDefinition],
    seed: u64,
) -> RhythmSimulationTimeline {
    simulate_rhythm_with_recordings(program, custom_blocks, &[], seed)
}

/// Simulates `program` over the rolling window with custom tiles and recorded clips resolved.
pub fn simulate_rhythm_with_recordings(
    program: &VisualProgram,
    custom_blocks: &[CustomBlockDefinition],
    recordings: &[RecordedClip],
    seed: u64,
) -> RhythmSimulationTimeline {
    let mut simulator = RhythmSimulator::new(program, custom_blocks, recordings, seed);
    simulator.run_passes(&program.statements);
    simulator.finish()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SimulationFlow {
    Continue,
    BreakLoop,
    StopScript,
    Halt,
}

struct RhythmSimulator<'run> {
    trigger: &'run TriggerBlock,
    custom_blocks: &'run [CustomBlockDefinition],
    recordings: &'run [RecordedClip],
    random_generator: StdRng,
    variables: HashMap<String, f64>,
    custom_call_stack: Vec<&'run str>,
    beats: Vec<SimulatedBeatEvent>,
    cursor_ms: f64,
    step_count: usize,
    attributed_block_id: BlockId,
    is_halted: bool,
    has_variable_jitter: bool,
    is_single_pass: bool,
}

impl<'run> RhythmSimulator<'run> {
    fn new(
        program: &'run VisualProgram,
        custom_blocks: &'run [CustomBlockDefinition],
        recordings: &'run [RecordedClip],
        seed: u64,
    ) -> Self {
        Self {
            trigger: &program.trigger,
            custom_blocks,
            recordings,
            random_generator: StdRng::seed_from_u64(seed),
            variables: HashMap::new(),
            custom_call_stack: Vec::with_capacity(MAX_CUSTOM_BLOCK_CALL_DEPTH),
            beats: Vec::new(),
            cursor_ms: 0.0,
            step_count: 0,
            attributed_block_id: BlockId(0),
            is_halted: false,
            has_variable_jitter: false,
            is_single_pass: false,
        }
    }

    fn run_passes(&mut self, statements: &'run [StatementBlock]) {
        if statements.is_empty() {
            return;
        }
        let is_looping_trigger = !matches!(self.trigger, TriggerBlock::OnInputPressed { .. });
        self.is_single_pass = !is_looping_trigger;
        while !self.is_halted {
            self.step_count = self.step_count.saturating_add(1);
            let pass_flow = self.run_statements(statements);
            if pass_flow == SimulationFlow::StopScript {
                self.is_single_pass = true;
            }
            if !is_looping_trigger || pass_flow == SimulationFlow::StopScript {
                break;
            }
            self.advance_clock(LOOP_YIELD_MS);
        }
    }

    fn run_statements(&mut self, statements: &'run [StatementBlock]) -> SimulationFlow {
        for block in statements {
            if self.custom_call_stack.is_empty() {
                self.attributed_block_id = block.id;
            }
            let block_flow = self.execute_block(block);
            if block_flow != SimulationFlow::Continue {
                return block_flow;
            }
        }
        SimulationFlow::Continue
    }

    fn execute_block(&mut self, block: &'run StatementBlock) -> SimulationFlow {
        self.step_count = self.step_count.saturating_add(1);
        if self.step_count > MAX_SIMULATION_STEPS || self.cursor_ms >= SIMULATION_WINDOW_MS {
            self.is_halted = true;
        }
        if self.is_halted {
            return SimulationFlow::Halt;
        }
        match &block.kind {
            StatementKind::IfThen {
                condition,
                then_blocks,
            } => self.run_branch(condition, then_blocks, &[]),
            StatementKind::IfThenElse {
                condition,
                then_blocks,
                else_blocks,
            } => self.run_branch(condition, then_blocks, else_blocks),
            StatementKind::WhileCondition {
                condition,
                body_blocks,
            } => self.run_while(condition, body_blocks),
            StatementKind::RepeatCount {
                repeat_count,
                body_blocks,
            } => self.run_repeat(*repeat_count, body_blocks),
            StatementKind::BreakLoop => SimulationFlow::BreakLoop,
            StatementKind::StopScript => SimulationFlow::StopScript,
            StatementKind::RunCustomBlock {
                custom_block_id, ..
            } => self.run_custom_block(custom_block_id),
            other_kind => {
                self.execute_leaf(other_kind);
                SimulationFlow::Continue
            }
        }
    }

    fn execute_leaf(&mut self, kind: &StatementKind) {
        match kind {
            StatementKind::MouseClick {
                mouse_button,
                hold_duration_ms,
            } => {
                let label = format!("Click {}", mouse_button.display_label());
                self.emit_beat(BeatCategory::MouseClick, label, *hold_duration_ms as f64);
            }
            StatementKind::MouseDown { mouse_button } => {
                let label = format!("Hold {}", mouse_button.display_label());
                self.emit_beat(BeatCategory::MouseHold, label, 0.0);
            }
            StatementKind::MouseMoveRelative {
                delta_x_px,
                delta_y_px,
            } => {
                let label = format!("Move {delta_x_px}, {delta_y_px} px");
                self.emit_beat(BeatCategory::MouseMove, label, 0.0);
            }
            StatementKind::MouseMoveTo { x_px, y_px } => {
                let label = format!("Move to ({x_px}, {y_px})");
                self.emit_beat(BeatCategory::MouseMove, label, 0.0);
            }
            StatementKind::MouseClickAt {
                mouse_button,
                x_px,
                y_px,
                hold_duration_ms,
            } => {
                self.advance_clock(POINTER_WARP_SETTLE_MS as f64);
                let label = format!("Click {} at ({x_px}, {y_px})", mouse_button.display_label());
                self.emit_beat(BeatCategory::MouseClick, label, *hold_duration_ms as f64);
            }
            StatementKind::HoldInputAndClickAt {
                hold_input,
                mouse_button,
                x_px,
                y_px,
                hold_duration_ms,
            } => {
                self.advance_clock((HOLD_MODIFIER_SETTLE_MS + POINTER_WARP_SETTLE_MS) as f64);
                let label = format!(
                    "Hold {} + {} at ({x_px}, {y_px})",
                    hold_input.display_label(),
                    mouse_button.display_label()
                );
                self.emit_beat(BeatCategory::MouseClick, label, *hold_duration_ms as f64);
                self.advance_clock(HOLD_MODIFIER_SETTLE_MS as f64);
            }
            StatementKind::PlayRecording {
                recording_id,
                cached_name,
                speed_multiplier,
                duration_ms,
                ..
            } => self.simulate_play_recording(
                recording_id,
                cached_name,
                *speed_multiplier,
                *duration_ms,
            ),
            StatementKind::MouseScroll { vertical_steps } => {
                let label = format!("Scroll {vertical_steps}");
                self.emit_beat(BeatCategory::MouseScroll, label, 0.0);
            }
            StatementKind::KeyTap {
                key_code,
                hold_duration_ms,
            } => {
                let label = format!("Key {}", key_code.display_label());
                self.emit_beat(BeatCategory::KeyAction, label, *hold_duration_ms as f64);
            }
            StatementKind::KeyDown { key_code } => {
                let label = format!("Key down {}", key_code.display_label());
                self.emit_beat(BeatCategory::KeyAction, label, 0.0);
            }
            StatementKind::KeyUp { key_code } => {
                let label = format!("Key up {}", key_code.display_label());
                self.emit_beat(BeatCategory::KeyAction, label, 0.0);
            }
            StatementKind::MouseHoldWhilePressed {
                button,
                watch_input,
            } => self.simulate_mouse_hold(*button, *watch_input),
            StatementKind::TypeText {
                text,
                keystroke_delay_ms,
                jitter_ms,
            } => self.simulate_type_text(text, *keystroke_delay_ms, *jitter_ms),
            StatementKind::WaitFixed { delay_ms } => self.advance_clock(*delay_ms as f64),
            StatementKind::WaitRandomUniform {
                min_delay_ms,
                max_delay_ms,
            } => {
                let sampled_delay_ms = self.sample_uniform_ms(*min_delay_ms, *max_delay_ms);
                self.advance_clock(sampled_delay_ms);
            }
            StatementKind::WaitRandomGaussian { .. } => self.simulate_gaussian_wait(kind),
            StatementKind::SetVariable {
                variable_name,
                value,
            } => self.store_variable(variable_name, *value),
            StatementKind::ChangeVariable {
                variable_name,
                delta_value,
            } => {
                let current_value = self.variables.get(variable_name).copied().unwrap_or(0.0);
                self.store_variable(variable_name, current_value + delta_value);
            }
            _ => {}
        }
    }

    fn run_branch(
        &mut self,
        condition: &ConditionExpr,
        then_blocks: &'run [StatementBlock],
        else_blocks: &'run [StatementBlock],
    ) -> SimulationFlow {
        if self.evaluate_condition(condition) {
            return self.run_statements(then_blocks);
        }
        self.run_statements(else_blocks)
    }

    fn run_while(
        &mut self,
        condition: &ConditionExpr,
        body_blocks: &'run [StatementBlock],
    ) -> SimulationFlow {
        for _iteration_index in 0..MAX_WHILE_ITERATIONS {
            if !self.evaluate_condition(condition) {
                break;
            }
            let body_flow = self.run_statements(body_blocks);
            if let Some(exit_flow) = self.finish_loop_iteration(body_flow) {
                return exit_flow;
            }
        }
        SimulationFlow::Continue
    }

    fn run_repeat(
        &mut self,
        repeat_count: u32,
        body_blocks: &'run [StatementBlock],
    ) -> SimulationFlow {
        for _iteration_index in 0..repeat_count.min(MAX_REPEAT_EXPANSION) {
            let body_flow = self.run_statements(body_blocks);
            if let Some(exit_flow) = self.finish_loop_iteration(body_flow) {
                return exit_flow;
            }
        }
        SimulationFlow::Continue
    }

    /// Returns `Some(flow)` when the surrounding loop must stop and report `flow`.
    fn finish_loop_iteration(&mut self, body_flow: SimulationFlow) -> Option<SimulationFlow> {
        match body_flow {
            SimulationFlow::Continue => {
                self.advance_clock(LOOP_YIELD_MS);
                None
            }
            SimulationFlow::BreakLoop => Some(SimulationFlow::Continue),
            SimulationFlow::StopScript => Some(SimulationFlow::StopScript),
            SimulationFlow::Halt => Some(SimulationFlow::Halt),
        }
    }

    fn run_custom_block(&mut self, custom_block_id: &str) -> SimulationFlow {
        let is_depth_exceeded = self.custom_call_stack.len() >= MAX_CUSTOM_BLOCK_CALL_DEPTH;
        let Some(definition) = lookup_custom_block(self.custom_blocks, custom_block_id) else {
            return SimulationFlow::StopScript;
        };
        let is_cyclic_call = self.custom_call_stack.contains(&definition.id.as_str());
        if is_depth_exceeded || is_cyclic_call {
            return SimulationFlow::StopScript;
        }
        self.custom_call_stack.push(definition.id.as_str());
        let custom_flow = self.run_statements(&definition.statements);
        self.custom_call_stack.pop();
        custom_flow
    }

    fn simulate_mouse_hold(&mut self, button: MouseButton, watch_input: InputTrigger) {
        if !self.is_chord_input(watch_input) {
            return;
        }
        let remaining_ms = (SIMULATION_WINDOW_MS - self.cursor_ms).max(0.0);
        let label = format!("Hold {}", button.display_label());
        self.emit_beat(BeatCategory::MouseHold, label, remaining_ms);
        self.cursor_ms = SIMULATION_WINDOW_MS;
        self.is_halted = true;
    }

    fn simulate_play_recording(
        &mut self,
        recording_id: &str,
        cached_name: &str,
        speed_multiplier: f64,
        fallback_duration_ms: u64,
    ) {
        let safe_speed = if speed_multiplier.is_finite() && speed_multiplier > 0.0 {
            speed_multiplier
        } else {
            1.0
        };
        let Some(clip) = lookup_recorded_clip(self.recordings, recording_id) else {
            let label = if cached_name.trim().is_empty() {
                "Recording".to_string()
            } else {
                format!("Play {}", cached_name.trim())
            };
            let scaled_duration_ms = (fallback_duration_ms as f64) / safe_speed;
            self.emit_beat(BeatCategory::MouseHold, label, scaled_duration_ms);
            return;
        };
        if clip.events.is_empty() {
            return;
        }
        let base_cursor_ms = self.cursor_ms;
        for event in &clip.events {
            if self.is_halted {
                break;
            }
            let event_offset_ms = (event.at_us as f64) / (1_000.0 * safe_speed);
            let target_cursor_ms = base_cursor_ms + event_offset_ms;
            if target_cursor_ms > self.cursor_ms {
                self.advance_clock(target_cursor_ms - self.cursor_ms);
            }
            if self.is_halted {
                break;
            }
            match event.action {
                RecordedInputAction::MouseDown { mouse_button } => {
                    let label = format!("Rec {}", mouse_button.display_label());
                    self.emit_beat(BeatCategory::MouseClick, label, 0.0);
                }
                RecordedInputAction::MouseMoveRelative { .. }
                | RecordedInputAction::MouseMoveAbsolute { .. } => {
                    let label = format!("Rec move ({})", clip.name);
                    self.emit_beat(BeatCategory::MouseMove, label, 0.0);
                }
                RecordedInputAction::MouseScroll { vertical_steps } => {
                    let label = format!("Rec scroll {vertical_steps}");
                    self.emit_beat(BeatCategory::MouseScroll, label, 0.0);
                }
                RecordedInputAction::KeyDown { key_code } => {
                    let label = format!("Rec {}", key_code.display_label());
                    self.emit_beat(BeatCategory::KeyAction, label, 0.0);
                }
                RecordedInputAction::MouseUp { .. } | RecordedInputAction::KeyUp { .. } => {}
            }
        }
    }

    fn simulate_type_text(&mut self, text: &str, keystroke_delay_ms: u64, jitter_ms: u64) {
        for character in text.chars() {
            if self.is_halted || clickforge_sdk::KeyCode::ascii_char_to_key(character).is_none() {
                continue;
            }
            let label = format!("Type '{character}'");
            self.emit_beat(BeatCategory::TypeText, label, TYPE_TEXT_KEY_HOLD_MS as f64);
            let lower_bound_ms = keystroke_delay_ms.saturating_sub(jitter_ms);
            let upper_bound_ms = keystroke_delay_ms.saturating_add(jitter_ms);
            let sampled_delay_ms = self.sample_uniform_ms(lower_bound_ms, upper_bound_ms);
            self.advance_clock(sampled_delay_ms);
        }
    }

    fn simulate_gaussian_wait(&mut self, kind: &StatementKind) {
        let StatementKind::WaitRandomGaussian {
            base_delay_ms,
            min_offset_ms,
            max_offset_ms,
            mean_offset_ms,
            std_dev_ms,
        } = kind
        else {
            return;
        };
        let base_ms = *base_delay_ms as f64;
        let Ok(offset_range) =
            GaussianRangeMs::new(*min_offset_ms, *max_offset_ms, *mean_offset_ms, *std_dev_ms)
        else {
            self.advance_clock(base_ms);
            return;
        };
        if *std_dev_ms > 0.0 && max_offset_ms > min_offset_ms {
            self.has_variable_jitter = true;
        }
        let sampled_offset_ms = offset_range.sample_clamped_with_rng(&mut self.random_generator);
        self.advance_clock(base_ms + sampled_offset_ms);
    }

    fn sample_uniform_ms(&mut self, min_delay_ms: u64, max_delay_ms: u64) -> f64 {
        if min_delay_ms >= max_delay_ms {
            return min_delay_ms as f64;
        }
        self.has_variable_jitter = true;
        self.random_generator
            .random_range(min_delay_ms..=max_delay_ms) as f64
    }

    fn evaluate_condition(&mut self, condition: &ConditionExpr) -> bool {
        match condition {
            ConditionExpr::IsInputPressed { input } => self.is_chord_input(*input),
            ConditionExpr::RandomChance { chance_percent } => self.roll_chance(*chance_percent),
            ConditionExpr::CompareVariable {
                variable_name,
                operator,
                target_value,
            } => {
                let current_value = self.variables.get(variable_name).copied().unwrap_or(0.0);
                operator.evaluate(current_value, *target_value)
            }
            ConditionExpr::Not { inner_condition } => !self.evaluate_condition(inner_condition),
            ConditionExpr::And {
                left_condition,
                right_condition,
            } => {
                self.evaluate_condition(left_condition) && self.evaluate_condition(right_condition)
            }
            ConditionExpr::Or {
                left_condition,
                right_condition,
            } => {
                self.evaluate_condition(left_condition) || self.evaluate_condition(right_condition)
            }
        }
    }

    fn roll_chance(&mut self, chance_percent: f64) -> bool {
        if !chance_percent.is_finite() || chance_percent <= 0.0 {
            return false;
        }
        if chance_percent >= CHANCE_PERCENT_RANGE_MAX {
            return true;
        }
        self.has_variable_jitter = true;
        let rolled_percent: f64 = self
            .random_generator
            .random_range(0.0_f64..CHANCE_PERCENT_RANGE_MAX);
        rolled_percent < chance_percent
    }

    fn is_chord_input(&self, input: InputTrigger) -> bool {
        self.trigger.all_trigger_inputs().contains(&input)
    }

    fn store_variable(&mut self, variable_name: &str, value: f64) {
        let is_known_variable = self.variables.contains_key(variable_name);
        if !value.is_finite()
            || (!is_known_variable && self.variables.len() >= MAX_SIMULATED_VARIABLES)
        {
            return;
        }
        self.variables.insert(variable_name.to_string(), value);
    }

    fn emit_beat(&mut self, category: BeatCategory, label: String, duration_ms: f64) {
        if self.beats.len() >= MAX_SIMULATED_BEATS || self.cursor_ms >= SIMULATION_WINDOW_MS {
            self.is_halted = true;
            return;
        }
        self.beats.push(SimulatedBeatEvent {
            timestamp_ms: self.cursor_ms,
            category,
            label,
            block_id: self.attributed_block_id,
            duration_ms,
        });
        self.advance_clock(duration_ms);
    }

    fn advance_clock(&mut self, duration_ms: f64) {
        if duration_ms.is_finite() && duration_ms > 0.0 {
            self.cursor_ms += duration_ms;
        }
        if self.cursor_ms >= SIMULATION_WINDOW_MS {
            self.is_halted = true;
        }
    }

    fn finish(self) -> RhythmSimulationTimeline {
        let span_limit_ms = if self.is_single_pass {
            f64::MAX
        } else {
            SIMULATION_WINDOW_MS
        };
        let simulated_span_ms = self.cursor_ms.min(span_limit_ms).max(MIN_ELAPSED_MS);
        RhythmSimulationTimeline::from_beats(
            self.beats,
            simulated_span_ms,
            self.is_single_pass,
            self.has_variable_jitter,
        )
    }
}
