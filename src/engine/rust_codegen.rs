mod expressions;
mod plan;
mod recording_emit;

use crate::engine::rust_codegen::expressions::{
    emit_gaussian_wait_lines, format_chord_pressed_expr, format_condition_expr, format_f64_literal,
    format_input_pressed_expr, indent_prefix, sanitize_single_line_comment,
};
use crate::engine::rust_codegen::plan::{
    CustomCodegenPlan, ProgramFeatureFlags, ResolvedCustomTile, inspect_program_features,
    slice_contains_wait_action, slice_ends_with_terminator,
};
use crate::engine::rust_codegen::recording_emit::{
    emit_hold_input_and_click_at, emit_play_recording,
};
use crate::models::{
    CustomBlockDefinition, RecordedClip, ScriptDocument, StatementBlock, StatementKind,
    TriggerBlock, VisualProgram,
};

const IDLE_POLL_DELAY_MS: u64 = 4;
const HOLD_POLL_DELAY_MS: u64 = 2;
const ANTI_SPIN_YIELD_DELAY_MS: u64 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum VariableBindingMode {
    Owned,
    MutRef,
    SharedRef,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlFlowContext {
    TriggerWhileHeld,
    TriggerOnToggle,
    TriggerOnPressed,
    TriggerLoopWhileActive,
    InnerLoopInRunScript,
    CustomTileRoot { returns_tile_flow: bool },
    InnerLoopInCustomTile { returns_tile_flow: bool },
}

impl ControlFlowContext {
    fn into_inner_loop(self) -> Self {
        match self {
            Self::TriggerWhileHeld
            | Self::TriggerOnToggle
            | Self::TriggerOnPressed
            | Self::TriggerLoopWhileActive
            | Self::InnerLoopInRunScript => Self::InnerLoopInRunScript,
            Self::CustomTileRoot { returns_tile_flow }
            | Self::InnerLoopInCustomTile { returns_tile_flow } => {
                Self::InnerLoopInCustomTile { returns_tile_flow }
            }
        }
    }

    fn stop_return_statement(self) -> &'static str {
        match self {
            Self::CustomTileRoot {
                returns_tile_flow: true,
            }
            | Self::InnerLoopInCustomTile {
                returns_tile_flow: true,
            } => "return Ok(TileFlow::StopScript);",
            _ => "return Ok(());",
        }
    }
}

/// Translates any Visual Block script into compiling native Rust using `clickforge_sdk`.
pub fn generate_rust_source_from_script(script: &ScriptDocument) -> String {
    generate_rust_source_with_libraries(script, &[], &[])
}

/// Translates a Visual Block script and its referenced custom tiles into compiling native Rust.
pub fn generate_rust_source_with_custom_blocks(
    script: &ScriptDocument,
    custom_blocks: &[CustomBlockDefinition],
) -> String {
    generate_rust_source_with_libraries(script, custom_blocks, &[])
}

/// Translates a Visual Block script, custom tiles, and recordings into standalone compiling Rust.
pub fn generate_rust_source_with_libraries(
    script: &ScriptDocument,
    custom_blocks: &[CustomBlockDefinition],
    recordings: &[RecordedClip],
) -> String {
    let program = &script.visual_program;
    let custom_plan = CustomCodegenPlan::build(program, custom_blocks);
    let feature_flags = inspect_program_features(program, &custom_plan);
    let mut output_lines = Vec::new();

    emit_imports(&feature_flags, &mut output_lines);
    output_lines.push(String::new());
    output_lines.push(format!(
        "// Exported from Visual Blocks script: {}",
        sanitize_single_line_comment(&script.name)
    ));
    output_lines.push(
        "pub fn run_script(script_context: &mut ScriptContext) -> ScriptResult<()> {".to_string(),
    );

    if feature_flags.uses_variables {
        let mutability_keyword = if feature_flags.mutates_variables {
            "let mut"
        } else {
            "let"
        };
        output_lines.push(format!(
            "    {mutability_keyword} script_variables: HashMap<&'static str, f64> = HashMap::new();"
        ));
    }

    emit_trigger_body(program, &custom_plan, recordings, &mut output_lines);

    output_lines.push("    Ok(())".to_string());
    output_lines.push("}".to_string());

    if custom_plan.uses_tile_flow {
        output_lines.push(String::new());
        output_lines.push("#[derive(Clone, Copy, PartialEq, Eq)]".to_string());
        output_lines.push("#[allow(dead_code)]".to_string());
        output_lines.push("enum TileFlow {".to_string());
        output_lines.push("    Continue,".to_string());
        output_lines.push("    BreakLoop,".to_string());
        output_lines.push("    StopScript,".to_string());
        output_lines.push("}".to_string());
    }

    for resolved_tile in &custom_plan.ordered_tiles {
        output_lines.push(String::new());
        emit_custom_tile_helper(resolved_tile, &custom_plan, recordings, &mut output_lines);
    }

    output_lines.join("\n")
}

fn emit_custom_tile_helper(
    resolved_tile: &ResolvedCustomTile<'_>,
    custom_plan: &CustomCodegenPlan<'_>,
    recordings: &[RecordedClip],
    output_lines: &mut Vec<String>,
) {
    let (parameter_suffix, binding_mode) = if resolved_tile.mutates_variables {
        (
            ", script_variables: &mut HashMap<&'static str, f64>",
            VariableBindingMode::MutRef,
        )
    } else if resolved_tile.uses_variables {
        (
            ", script_variables: &HashMap<&'static str, f64>",
            VariableBindingMode::SharedRef,
        )
    } else {
        ("", VariableBindingMode::Owned)
    };
    let returns_tile_flow = custom_plan.uses_tile_flow;
    let return_type_name = if returns_tile_flow {
        "ScriptResult<TileFlow>"
    } else {
        "ScriptResult<()>"
    };

    output_lines.push(format!(
        "// Custom tile: {}",
        sanitize_single_line_comment(&resolved_tile.definition.name)
    ));
    output_lines.push(format!(
        "fn {}(script_context: &mut ScriptContext{parameter_suffix}) -> {return_type_name} {{",
        resolved_tile.function_name
    ));
    emit_statement_slice(
        &resolved_tile.definition.statements,
        1,
        custom_plan,
        recordings,
        binding_mode,
        ControlFlowContext::CustomTileRoot { returns_tile_flow },
        output_lines,
    );
    if !slice_ends_with_terminator(&resolved_tile.definition.statements) {
        let trailing_return = if returns_tile_flow {
            "    Ok(TileFlow::Continue)"
        } else {
            "    Ok(())"
        };
        output_lines.push(trailing_return.to_string());
    }
    output_lines.push("}".to_string());
}

fn emit_imports(feature_flags: &ProgramFeatureFlags, output_lines: &mut Vec<String>) {
    if feature_flags.uses_variables {
        output_lines.push("use std::collections::HashMap;".to_string());
        output_lines.push(String::new());
    }

    let mut sdk_items = Vec::new();
    if feature_flags.uses_gaussian_range {
        sdk_items.push("GaussianRangeMs");
    }
    if feature_flags.uses_input_trigger {
        sdk_items.push("InputTrigger");
    }
    if feature_flags.uses_key_code {
        sdk_items.push("KeyCode");
    }
    if feature_flags.uses_mouse_button {
        sdk_items.push("MouseButton");
    }
    if feature_flags.uses_recorded_events {
        sdk_items.push("RecordedInputAction");
        sdk_items.push("RecordedInputEvent");
    }
    sdk_items.push("ScriptContext");
    sdk_items.push("ScriptResult");

    output_lines.push(format!("use clickforge_sdk::{{{}}};", sdk_items.join(", ")));
    if feature_flags.uses_random_chance {
        output_lines.push("use rand::RngExt;".to_string());
    }
}

fn emit_trigger_body(
    program: &VisualProgram,
    custom_plan: &CustomCodegenPlan<'_>,
    recordings: &[RecordedClip],
    output_lines: &mut Vec<String>,
) {
    let body_has_wait = slice_contains_wait_action(&program.statements, custom_plan, 0);

    match &program.trigger {
        TriggerBlock::WhileInputHeld {
            trigger_input,
            additional_held_inputs,
        } => {
            let input_expr = format_chord_pressed_expr(*trigger_input, additional_held_inputs);
            output_lines.push("    while !script_context.should_stop() {".to_string());
            output_lines.push(format!("        if {input_expr} {{"));
            emit_statement_slice(
                &program.statements,
                3,
                custom_plan,
                recordings,
                VariableBindingMode::Owned,
                ControlFlowContext::TriggerWhileHeld,
                output_lines,
            );
            if !body_has_wait && !slice_ends_with_terminator(&program.statements) {
                output_lines.push(format!(
                    "{}script_context.wait_fixed_ms({ANTI_SPIN_YIELD_DELAY_MS})?;",
                    indent_prefix(3)
                ));
            }
            output_lines.push("        } else {".to_string());
            output_lines.push(format!(
                "            script_context.wait_fixed_ms({IDLE_POLL_DELAY_MS})?;"
            ));
            output_lines.push("        }".to_string());
            output_lines.push("    }".to_string());
        }
        TriggerBlock::OnInputToggle {
            trigger_input,
            additional_held_inputs,
        } => {
            let input_expr = format_chord_pressed_expr(*trigger_input, additional_held_inputs);
            output_lines.push("    let mut is_toggle_active = false;".to_string());
            output_lines.push(format!("    let mut was_trigger_pressed = {input_expr};"));
            output_lines.push("    while !script_context.should_stop() {".to_string());
            output_lines.push(format!("        let is_trigger_pressed = {input_expr};"));
            output_lines
                .push("        if is_trigger_pressed && !was_trigger_pressed {".to_string());
            output_lines.push("            is_toggle_active = !is_toggle_active;".to_string());
            output_lines.push("        }".to_string());
            output_lines.push("        was_trigger_pressed = is_trigger_pressed;".to_string());
            output_lines.push("        if is_toggle_active {".to_string());
            emit_statement_slice(
                &program.statements,
                3,
                custom_plan,
                recordings,
                VariableBindingMode::Owned,
                ControlFlowContext::TriggerOnToggle,
                output_lines,
            );
            if !body_has_wait && !slice_ends_with_terminator(&program.statements) {
                output_lines.push(format!(
                    "{}script_context.wait_fixed_ms({ANTI_SPIN_YIELD_DELAY_MS})?;",
                    indent_prefix(3)
                ));
            }
            output_lines.push("        } else {".to_string());
            output_lines.push(format!(
                "            script_context.wait_fixed_ms({IDLE_POLL_DELAY_MS})?;"
            ));
            output_lines.push("        }".to_string());
            output_lines.push("    }".to_string());
        }
        TriggerBlock::OnInputPressed {
            trigger_input,
            additional_held_inputs,
        } => {
            let input_expr = format_chord_pressed_expr(*trigger_input, additional_held_inputs);
            output_lines.push(format!("    let mut was_trigger_pressed = {input_expr};"));
            output_lines.push("    while !script_context.should_stop() {".to_string());
            output_lines.push(format!("        let is_trigger_pressed = {input_expr};"));
            output_lines
                .push("        if is_trigger_pressed && !was_trigger_pressed {".to_string());
            output_lines.push("            was_trigger_pressed = true;".to_string());
            emit_statement_slice(
                &program.statements,
                3,
                custom_plan,
                recordings,
                VariableBindingMode::Owned,
                ControlFlowContext::TriggerOnPressed,
                output_lines,
            );
            output_lines.push("        } else {".to_string());
            output_lines.push("            was_trigger_pressed = is_trigger_pressed;".to_string());
            output_lines.push(format!(
                "            script_context.wait_fixed_ms({IDLE_POLL_DELAY_MS})?;"
            ));
            output_lines.push("        }".to_string());
            output_lines.push("    }".to_string());
        }
        TriggerBlock::LoopWhileActive => {
            output_lines.push("    while !script_context.should_stop() {".to_string());
            emit_statement_slice(
                &program.statements,
                2,
                custom_plan,
                recordings,
                VariableBindingMode::Owned,
                ControlFlowContext::TriggerLoopWhileActive,
                output_lines,
            );
            if !body_has_wait && !slice_ends_with_terminator(&program.statements) {
                output_lines.push(format!(
                    "{}script_context.wait_fixed_ms({ANTI_SPIN_YIELD_DELAY_MS})?;",
                    indent_prefix(2)
                ));
            }
            output_lines.push("    }".to_string());
        }
    }
}

fn emit_statement_slice(
    statements: &[StatementBlock],
    indent_level: usize,
    custom_plan: &CustomCodegenPlan<'_>,
    recordings: &[RecordedClip],
    binding_mode: VariableBindingMode,
    control_flow: ControlFlowContext,
    output_lines: &mut Vec<String>,
) {
    for block in statements {
        emit_single_statement(
            &block.kind,
            indent_level,
            custom_plan,
            recordings,
            binding_mode,
            control_flow,
            output_lines,
        );
    }
}

fn emit_single_statement(
    kind: &StatementKind,
    indent_level: usize,
    custom_plan: &CustomCodegenPlan<'_>,
    recordings: &[RecordedClip],
    binding_mode: VariableBindingMode,
    control_flow: ControlFlowContext,
    output_lines: &mut Vec<String>,
) {
    let prefix = indent_prefix(indent_level);
    match kind {
        StatementKind::IfThen {
            condition,
            then_blocks,
        } => {
            let condition_code = format_condition_expr(condition);
            output_lines.push(format!("{prefix}if {condition_code} {{"));
            emit_statement_slice(
                then_blocks,
                indent_level.saturating_add(1),
                custom_plan,
                recordings,
                binding_mode,
                control_flow,
                output_lines,
            );
            output_lines.push(format!("{prefix}}}"));
        }
        StatementKind::IfThenElse {
            condition,
            then_blocks,
            else_blocks,
        } => {
            let condition_code = format_condition_expr(condition);
            output_lines.push(format!("{prefix}if {condition_code} {{"));
            emit_statement_slice(
                then_blocks,
                indent_level.saturating_add(1),
                custom_plan,
                recordings,
                binding_mode,
                control_flow,
                output_lines,
            );
            output_lines.push(format!("{prefix}}} else {{"));
            emit_statement_slice(
                else_blocks,
                indent_level.saturating_add(1),
                custom_plan,
                recordings,
                binding_mode,
                control_flow,
                output_lines,
            );
            output_lines.push(format!("{prefix}}}"));
        }
        StatementKind::WhileCondition {
            condition,
            body_blocks,
        } => {
            let condition_code = format_condition_expr(condition);
            output_lines.push(format!(
                "{prefix}while !script_context.should_stop() && ({condition_code}) {{"
            ));
            emit_statement_slice(
                body_blocks,
                indent_level.saturating_add(1),
                custom_plan,
                recordings,
                binding_mode,
                control_flow.into_inner_loop(),
                output_lines,
            );
            if !slice_contains_wait_action(body_blocks, custom_plan, 0)
                && !slice_ends_with_terminator(body_blocks)
            {
                output_lines.push(format!(
                    "{}script_context.wait_fixed_ms({ANTI_SPIN_YIELD_DELAY_MS})?;",
                    indent_prefix(indent_level.saturating_add(1))
                ));
            }
            output_lines.push(format!("{prefix}}}"));
        }
        StatementKind::RepeatCount {
            repeat_count,
            body_blocks,
        } => {
            let inner_prefix = indent_prefix(indent_level.saturating_add(1));
            output_lines.push(format!(
                "{prefix}for _iteration_index in 0..{repeat_count}_u32 {{"
            ));
            output_lines.push(format!("{inner_prefix}if script_context.should_stop() {{"));
            output_lines.push(format!(
                "{}{}",
                indent_prefix(indent_level.saturating_add(2)),
                control_flow.stop_return_statement()
            ));
            output_lines.push(format!("{inner_prefix}}}"));
            emit_statement_slice(
                body_blocks,
                indent_level.saturating_add(1),
                custom_plan,
                recordings,
                binding_mode,
                control_flow.into_inner_loop(),
                output_lines,
            );
            output_lines.push(format!("{prefix}}}"));
        }
        StatementKind::BreakLoop => emit_break_loop_statement(&prefix, control_flow, output_lines),
        StatementKind::StopScript => {
            output_lines.push(format!("{prefix}{}", control_flow.stop_return_statement()));
        }
        StatementKind::DoNothing => {
            output_lines.push(format!("{prefix}// Do nothing (explicit no-op block)"));
        }
        StatementKind::MouseClick {
            mouse_button,
            hold_duration_ms,
        } => output_lines.push(format!(
            "{prefix}script_context.mouse_click(MouseButton::{mouse_button:?}, {hold_duration_ms})?;"
        )),
        StatementKind::MouseDown { mouse_button } => output_lines.push(format!(
            "{prefix}script_context.mouse_down(MouseButton::{mouse_button:?})?;"
        )),
        StatementKind::MouseUp { mouse_button } => output_lines.push(format!(
            "{prefix}script_context.mouse_up(MouseButton::{mouse_button:?})?;"
        )),
        StatementKind::MouseHoldWhilePressed {
            button,
            watch_input,
        } => {
            let watch_expr = format_input_pressed_expr(*watch_input);
            let inner_prefix = indent_prefix(indent_level.saturating_add(1));
            let loop_prefix = indent_prefix(indent_level.saturating_add(2));
            output_lines.push(format!("{prefix}if {watch_expr} {{"));
            output_lines.push(format!(
                "{inner_prefix}script_context.mouse_down(MouseButton::{button:?})?;"
            ));
            output_lines.push(format!(
                "{inner_prefix}while !script_context.should_stop() && {watch_expr} {{"
            ));
            output_lines.push(format!(
                "{loop_prefix}script_context.wait_fixed_ms({HOLD_POLL_DELAY_MS})?;"
            ));
            output_lines.push(format!("{inner_prefix}}}"));
            output_lines.push(format!(
                "{inner_prefix}script_context.mouse_up(MouseButton::{button:?})?;"
            ));
            output_lines.push(format!("{prefix}}}"));
        }
        StatementKind::MouseMoveRelative {
            delta_x_px,
            delta_y_px,
        } => output_lines.push(format!(
            "{prefix}script_context.mouse_move_relative({delta_x_px}, {delta_y_px})?;"
        )),
        StatementKind::MouseMoveTo { x_px, y_px } => output_lines.push(format!(
            "{prefix}script_context.mouse_move_absolute({x_px}, {y_px})?;"
        )),
        StatementKind::MouseClickAt {
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => output_lines.push(format!(
            "{prefix}script_context.mouse_click_at(MouseButton::{mouse_button:?}, {x_px}, {y_px}, {hold_duration_ms})?;"
        )),
        StatementKind::HoldInputAndClickAt {
            hold_input,
            mouse_button,
            x_px,
            y_px,
            hold_duration_ms,
        } => emit_hold_input_and_click_at(
            &prefix,
            *hold_input,
            *mouse_button,
            *x_px,
            *y_px,
            *hold_duration_ms,
            output_lines,
        ),
        StatementKind::PlayRecording {
            recording_id,
            cached_name,
            speed_multiplier,
            ..
        } => emit_play_recording(
            &prefix,
            recording_id,
            cached_name,
            *speed_multiplier,
            recordings,
            output_lines,
        ),
        StatementKind::MouseScroll { vertical_steps } => output_lines.push(format!(
            "{prefix}script_context.mouse_scroll({vertical_steps})?;"
        )),
        StatementKind::KeyTap {
            key_code,
            hold_duration_ms,
        } => output_lines.push(format!(
            "{prefix}script_context.key_tap(KeyCode::{key_code:?}, {hold_duration_ms})?;"
        )),
        StatementKind::KeyDown { key_code } => output_lines.push(format!(
            "{prefix}script_context.key_down(KeyCode::{key_code:?})?;"
        )),
        StatementKind::KeyUp { key_code } => output_lines.push(format!(
            "{prefix}script_context.key_up(KeyCode::{key_code:?})?;"
        )),
        StatementKind::TypeText {
            text,
            keystroke_delay_ms,
            jitter_ms,
        } => output_lines.push(format!(
            "{prefix}script_context.type_text({text:?}, {keystroke_delay_ms}, {jitter_ms})?;"
        )),
        StatementKind::WaitFixed { delay_ms } => output_lines.push(format!(
            "{prefix}script_context.wait_fixed_ms({delay_ms})?;"
        )),
        StatementKind::WaitRandomUniform {
            min_delay_ms,
            max_delay_ms,
        } => output_lines.push(format!(
            "{prefix}script_context.wait_uniform_ms({min_delay_ms}, {max_delay_ms})?;"
        )),
        StatementKind::WaitRandomGaussian {
            base_delay_ms,
            min_offset_ms,
            max_offset_ms,
            mean_offset_ms,
            std_dev_ms,
        } => emit_gaussian_wait_lines(
            *base_delay_ms,
            *min_offset_ms,
            *max_offset_ms,
            *mean_offset_ms,
            *std_dev_ms,
            &prefix,
            output_lines,
        ),
        StatementKind::SetVariable {
            variable_name,
            value,
        } => output_lines.push(format!(
            "{prefix}script_variables.insert({variable_name:?}, {});",
            format_f64_literal(*value)
        )),
        StatementKind::ChangeVariable {
            variable_name,
            delta_value,
        } => {
            output_lines.push(format!(
                "{prefix}let updated_value = script_variables.get({variable_name:?}).copied().unwrap_or(0.0_f64) + {};",
                format_f64_literal(*delta_value)
            ));
            output_lines.push(format!(
                "{prefix}script_variables.insert({variable_name:?}, updated_value);"
            ));
        }
        StatementKind::RunCustomBlock {
            custom_block_id,
            cached_name,
        } => emit_custom_block_invocation(
            custom_block_id,
            cached_name,
            indent_level,
            custom_plan,
            binding_mode,
            control_flow,
            output_lines,
        ),
    }
}

fn emit_break_loop_statement(
    prefix: &str,
    control_flow: ControlFlowContext,
    output_lines: &mut Vec<String>,
) {
    match control_flow {
        ControlFlowContext::TriggerWhileHeld => {
            output_lines.push(format!(
                "{prefix}script_context.wait_fixed_ms({IDLE_POLL_DELAY_MS})?;"
            ));
            output_lines.push(format!("{prefix}continue;"));
        }
        ControlFlowContext::TriggerOnToggle => {
            output_lines.push(format!("{prefix}is_toggle_active = false;"));
            output_lines.push(format!("{prefix}continue;"));
        }
        ControlFlowContext::TriggerOnPressed => {
            output_lines.push(format!("{prefix}continue;"));
        }
        ControlFlowContext::TriggerLoopWhileActive => {
            output_lines.push(format!("{prefix}return Ok(());"));
        }
        ControlFlowContext::InnerLoopInRunScript
        | ControlFlowContext::InnerLoopInCustomTile { .. } => {
            output_lines.push(format!("{prefix}break;"));
        }
        ControlFlowContext::CustomTileRoot {
            returns_tile_flow: true,
        } => {
            output_lines.push(format!("{prefix}return Ok(TileFlow::BreakLoop);"));
        }
        ControlFlowContext::CustomTileRoot {
            returns_tile_flow: false,
        } => {
            output_lines.push(format!("{prefix}return Ok(());"));
        }
    }
}

fn emit_custom_block_invocation(
    custom_block_id: &str,
    cached_name: &str,
    indent_level: usize,
    custom_plan: &CustomCodegenPlan<'_>,
    binding_mode: VariableBindingMode,
    control_flow: ControlFlowContext,
    output_lines: &mut Vec<String>,
) {
    let prefix = indent_prefix(indent_level);
    let Some(resolved_tile) = custom_plan.lookup_tile(custom_block_id) else {
        output_lines.push(format!(
            "{prefix}// Missing custom tile: {} ({})",
            sanitize_single_line_comment(cached_name),
            sanitize_single_line_comment(custom_block_id)
        ));
        return;
    };

    let variable_arg = if resolved_tile.mutates_variables {
        match binding_mode {
            VariableBindingMode::Owned => ", &mut script_variables",
            VariableBindingMode::MutRef | VariableBindingMode::SharedRef => ", script_variables",
        }
    } else if resolved_tile.uses_variables {
        match binding_mode {
            VariableBindingMode::Owned => ", &script_variables",
            VariableBindingMode::MutRef | VariableBindingMode::SharedRef => ", script_variables",
        }
    } else {
        ""
    };

    if !custom_plan.uses_tile_flow {
        output_lines.push(format!(
            "{prefix}{}(script_context{variable_arg})?;",
            resolved_tile.function_name
        ));
        return;
    }

    let arm_prefix = indent_prefix(indent_level.saturating_add(1));
    output_lines.push(format!(
        "{prefix}match {}(script_context{variable_arg})? {{",
        resolved_tile.function_name
    ));
    output_lines.push(format!("{arm_prefix}TileFlow::Continue => {{}}"));
    match control_flow {
        ControlFlowContext::TriggerWhileHeld => {
            output_lines.push(format!(
                "{arm_prefix}TileFlow::BreakLoop => {{ script_context.wait_fixed_ms({IDLE_POLL_DELAY_MS})?; continue; }}"
            ));
            output_lines.push(format!(
                "{arm_prefix}TileFlow::StopScript => return Ok(()),"
            ));
        }
        ControlFlowContext::TriggerOnToggle => {
            output_lines.push(format!(
                "{arm_prefix}TileFlow::BreakLoop => {{ is_toggle_active = false; continue; }}"
            ));
            output_lines.push(format!(
                "{arm_prefix}TileFlow::StopScript => return Ok(()),"
            ));
        }
        ControlFlowContext::TriggerOnPressed => {
            output_lines.push(format!("{arm_prefix}TileFlow::BreakLoop => continue,"));
            output_lines.push(format!(
                "{arm_prefix}TileFlow::StopScript => return Ok(()),"
            ));
        }
        ControlFlowContext::TriggerLoopWhileActive => {
            output_lines.push(format!(
                "{arm_prefix}TileFlow::BreakLoop | TileFlow::StopScript => return Ok(()),"
            ));
        }
        ControlFlowContext::InnerLoopInRunScript => {
            output_lines.push(format!("{arm_prefix}TileFlow::BreakLoop => break,"));
            output_lines.push(format!(
                "{arm_prefix}TileFlow::StopScript => return Ok(()),"
            ));
        }
        ControlFlowContext::CustomTileRoot { .. } => {
            output_lines.push(format!(
                "{arm_prefix}TileFlow::BreakLoop => return Ok(TileFlow::BreakLoop),"
            ));
            output_lines.push(format!(
                "{arm_prefix}TileFlow::StopScript => return Ok(TileFlow::StopScript),"
            ));
        }
        ControlFlowContext::InnerLoopInCustomTile { .. } => {
            output_lines.push(format!("{arm_prefix}TileFlow::BreakLoop => break,"));
            output_lines.push(format!(
                "{arm_prefix}TileFlow::StopScript => return Ok(TileFlow::StopScript),"
            ));
        }
    }
    output_lines.push(format!("{prefix}}}"));
}

#[cfg(test)]
#[path = "rust_codegen_tests.rs"]
mod tests;
