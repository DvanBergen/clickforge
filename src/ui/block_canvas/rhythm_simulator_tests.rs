//! Unit tests for the dry-run rhythm simulator.

use clickforge_sdk::KeyCode;

use super::rhythm_simulator::*;
use crate::models::CustomBlockColor;
use crate::models::{
    BlockId, ConditionExpr, CustomBlockDefinition, StatementBlock, StatementKind, TriggerBlock,
    VisualProgram,
};
use clickforge_sdk::{InputTrigger, MouseButton};

const TEST_SEED: u64 = 7;

fn looping_program(statements: Vec<StatementKind>) -> VisualProgram {
    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    for statement in statements {
        program.append_root_block(statement);
    }
    program
}

fn left_click(hold_duration_ms: u64) -> StatementKind {
    StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms,
    }
}

#[test]
fn empty_program_yields_empty_timeline() {
    let timeline = simulate_rhythm(&looping_program(Vec::new()), &[], TEST_SEED);
    assert!(timeline.beats.is_empty());
    assert_eq!(
        timeline.summary_line(),
        "No actions in the simulated window"
    );
}

#[test]
fn do_nothing_loop_terminates_without_beats() {
    let program = looping_program(vec![StatementKind::DoNothing]);
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    assert!(timeline.beats.is_empty());
}

#[test]
fn fixed_wait_loop_has_steady_gaps_and_no_jitter() {
    let program = looping_program(vec![
        left_click(10),
        StatementKind::WaitFixed { delay_ms: 50 },
    ]);
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    assert!(!timeline.has_variable_jitter);
    assert!((timeline.gap_median_ms - 60.25).abs() < 1e-6);
    assert!((timeline.gap_p5_ms - timeline.gap_p95_ms).abs() < 1e-6);
    assert!(timeline.summary_line().contains("gap 60 ms (p5-p95)"));
}

#[test]
fn uniform_wait_is_seed_deterministic_and_bounded() {
    let program = looping_program(vec![
        left_click(0),
        StatementKind::WaitRandomUniform {
            min_delay_ms: 55,
            max_delay_ms: 65,
        },
    ]);
    let first_run = simulate_rhythm(&program, &[], TEST_SEED);
    let second_run = simulate_rhythm(&program, &[], TEST_SEED);
    let other_seed_run = simulate_rhythm(&program, &[], TEST_SEED + 1);
    assert_eq!(first_run, second_run);
    assert_ne!(first_run.beats, other_seed_run.beats);
    assert!(first_run.has_variable_jitter);
    assert!(first_run.gap_p5_ms >= 55.0 && first_run.gap_p95_ms <= 65.25);
}

#[test]
fn gaussian_wait_marks_jitter_and_stays_in_range() {
    let program = looping_program(vec![
        left_click(0),
        StatementKind::WaitRandomGaussian {
            base_delay_ms: 45,
            min_offset_ms: 10.0,
            max_offset_ms: 20.0,
            mean_offset_ms: 15.0,
            std_dev_ms: 2.5,
        },
    ]);
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    assert!(timeline.has_variable_jitter);
    assert!(timeline.gap_p5_ms >= 55.0 && timeline.gap_p95_ms <= 65.25);
}

#[test]
fn on_pressed_trigger_runs_one_pass() {
    let mut program = VisualProgram::new(TriggerBlock::OnInputPressed {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(left_click(20));
    program.append_root_block(StatementKind::KeyTap {
        key_code: KeyCode::A,
        hold_duration_ms: 20,
    });
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    assert!(timeline.is_single_pass);
    assert_eq!(timeline.beats.len(), 2);
    assert!(
        timeline
            .summary_line()
            .starts_with("Single pass  |  2 actions in")
    );
}

#[test]
fn repeat_count_expands_body_and_stop_script_ends_run() {
    let mut program = looping_program(Vec::new());
    let body_block = program.create_block(left_click(0));
    program.append_root_block(StatementKind::RepeatCount {
        repeat_count: 3,
        body_blocks: vec![body_block],
    });
    program.append_root_block(StatementKind::StopScript);
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    assert_eq!(timeline.beats.len(), 3);
    assert!(timeline.is_single_pass);
}

#[test]
fn if_else_follows_chance_extremes() {
    let mut program = looping_program(Vec::new());
    let then_block = program.create_block(left_click(0));
    let else_block = program.create_block(StatementKind::KeyTap {
        key_code: KeyCode::B,
        hold_duration_ms: 0,
    });
    let build_branch = |chance_percent: f64| StatementKind::IfThenElse {
        condition: ConditionExpr::RandomChance { chance_percent },
        then_blocks: vec![then_block.clone()],
        else_blocks: vec![else_block.clone()],
    };
    let mut always_program = program.clone();
    always_program.append_root_block(build_branch(100.0));
    let mut never_program = program;
    never_program.append_root_block(build_branch(0.0));
    let always_timeline = simulate_rhythm(&always_program, &[], TEST_SEED);
    let never_timeline = simulate_rhythm(&never_program, &[], TEST_SEED);
    assert_eq!(always_timeline.beats[0].category, BeatCategory::MouseClick);
    assert_eq!(never_timeline.beats[0].category, BeatCategory::KeyAction);
}

#[test]
fn mouse_hold_only_fires_for_trigger_chord_inputs() {
    let trigger_input = InputTrigger::Mouse(MouseButton::Right);
    let hold_block = |watch_input| StatementKind::MouseHoldWhilePressed {
        button: MouseButton::Left,
        watch_input,
    };
    let mut chord_program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input,
        additional_held_inputs: Vec::new(),
    });
    chord_program.append_root_block(hold_block(trigger_input));
    let held_timeline = simulate_rhythm(&chord_program, &[], TEST_SEED);
    assert_eq!(held_timeline.beats.len(), 1);
    assert_eq!(held_timeline.beats[0].category, BeatCategory::MouseHold);

    let mut foreign_program = VisualProgram::new(chord_program.trigger.clone());
    foreign_program.append_root_block(hold_block(InputTrigger::Key(KeyCode::Q)));
    assert!(
        simulate_rhythm(&foreign_program, &[], TEST_SEED)
            .beats
            .is_empty()
    );
}

#[test]
fn custom_block_beats_are_attributed_to_the_calling_block() -> Result<(), String> {
    let mut definition = CustomBlockDefinition::new_empty("burst", "", CustomBlockColor::Teal);
    definition.statements = vec![StatementBlock {
        id: BlockId(900),
        kind: left_click(5),
    }];
    let mut program = looping_program(Vec::new());
    let call_id = program.append_root_block(StatementKind::RunCustomBlock {
        custom_block_id: definition.id.clone(),
        cached_name: definition.name.clone(),
    });
    let timeline = simulate_rhythm(&program, &[definition], TEST_SEED);
    let first_beat = timeline.beats.first().ok_or("expected a beat")?;
    assert_eq!(first_beat.block_id, call_id);
    Ok(())
}

#[test]
fn self_recursive_custom_block_terminates() {
    let mut definition = CustomBlockDefinition::new_empty("loopy", "", CustomBlockColor::Coral);
    definition.statements = vec![StatementBlock {
        id: BlockId(1),
        kind: StatementKind::RunCustomBlock {
            custom_block_id: definition.id.clone(),
            cached_name: "loopy".to_string(),
        },
    }];
    let program = looping_program(vec![StatementKind::RunCustomBlock {
        custom_block_id: definition.id.clone(),
        cached_name: "loopy".to_string(),
    }]);
    let timeline = simulate_rhythm(&program, &[definition], TEST_SEED);
    assert!(timeline.beats.is_empty());
    assert!(timeline.is_single_pass);
}

#[test]
fn type_text_emits_one_beat_per_mappable_character() {
    let program = looping_program(vec![StatementKind::TypeText {
        text: "ab\u{e9}".to_string(),
        keystroke_delay_ms: 30,
        jitter_ms: 0,
    }]);
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    let first_pass_beats = timeline
        .beats
        .iter()
        .take(2)
        .filter(|beat| beat.category == BeatCategory::TypeText)
        .count();
    assert_eq!(first_pass_beats, 2);
    assert!((timeline.beats[1].timestamp_ms - 38.0).abs() < 1e-6);
}

#[test]
fn unbounded_click_loop_respects_beat_and_window_caps() {
    let timeline = simulate_rhythm(&looping_program(vec![left_click(0)]), &[], TEST_SEED);
    assert!(timeline.beats.len() <= MAX_SIMULATED_BEATS);
    assert!(
        timeline
            .beats
            .iter()
            .all(|beat| beat.timestamp_ms < SIMULATION_WINDOW_MS)
    );
    assert!(timeline.actions_per_second.is_finite());
}

#[test]
fn window_ends_after_two_seconds_of_virtual_time() {
    let program = looping_program(vec![
        left_click(0),
        StatementKind::WaitFixed { delay_ms: 100 },
    ]);
    let timeline = simulate_rhythm(&program, &[], TEST_SEED);
    assert!(timeline.beats.len() <= 20);
    assert!(timeline.actions_per_second > 9.0 && timeline.actions_per_second < 11.0);
}

#[test]
fn signature_is_stable_and_changes_with_edits() {
    let mut program = looping_program(vec![left_click(10)]);
    let baseline_signature = compute_program_signature(&program, &[]);
    assert_eq!(
        baseline_signature,
        compute_program_signature(&program.clone(), &[])
    );
    program.append_root_block(StatementKind::WaitFixed { delay_ms: 5 });
    assert_ne!(baseline_signature, compute_program_signature(&program, &[]));
}

#[test]
fn simulates_screen_position_and_recording_playback_blocks() {
    use clickforge_sdk::{RecordedInputAction, RecordedInputEvent};

    use crate::models::RecordedClip;

    let clip = RecordedClip::from_events(
        "Burst Combo",
        "",
        vec![
            RecordedInputEvent {
                at_us: 0,
                action: RecordedInputAction::KeyDown {
                    key_code: KeyCode::E,
                },
            },
            RecordedInputEvent {
                at_us: 20_000,
                action: RecordedInputAction::MouseDown {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 40_000,
                action: RecordedInputAction::MouseUp {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 50_000,
                action: RecordedInputAction::KeyUp {
                    key_code: KeyCode::E,
                },
            },
        ],
    );
    let mut program = VisualProgram::new(TriggerBlock::OnInputPressed {
        trigger_input: InputTrigger::Key(KeyCode::F6),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::MouseMoveTo {
        x_px: 640,
        y_px: 360,
    });
    program.append_root_block(StatementKind::MouseClickAt {
        mouse_button: MouseButton::Left,
        x_px: 800,
        y_px: 450,
        hold_duration_ms: 12,
    });
    program.append_root_block(StatementKind::HoldInputAndClickAt {
        hold_input: InputTrigger::Key(KeyCode::LeftShift),
        mouse_button: MouseButton::Right,
        x_px: 900,
        y_px: 500,
        hold_duration_ms: 10,
    });
    program.append_root_block(clip.to_statement_kind());

    let timeline = simulate_rhythm_with_recordings(&program, &[], &[clip], TEST_SEED);
    assert!(timeline.is_single_pass);
    assert!(
        timeline
            .beats
            .iter()
            .any(|beat| beat.category == BeatCategory::MouseMove && beat.label.contains("640"))
    );
    assert!(
        timeline
            .beats
            .iter()
            .any(|beat| beat.category == BeatCategory::MouseClick && beat.label.contains("800"))
    );
    assert!(
        timeline
            .beats
            .iter()
            .any(|beat| beat.category == BeatCategory::MouseClick && beat.label.contains("900"))
    );
    assert!(
        timeline
            .beats
            .iter()
            .any(|beat| beat.category == BeatCategory::KeyAction && beat.label.contains("Rec E"))
    );
}
