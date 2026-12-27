use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use clickforge_sdk::{InputTrigger, KeyCode, MouseButton};

use super::*;
use crate::models::{ComparisonOperator, CustomBlockColor, CustomBlockDefinition, InputError};

#[derive(Debug, Clone, PartialEq, Eq)]
enum RecordedEvent {
    MouseDown(MouseButton),
    MouseUp(MouseButton),
    MouseMove(i32, i32),
    MouseMoveAbs(i32, i32),
    MouseScroll(i32),
    KeyDown(KeyCode),
    KeyUp(KeyCode),
    ReleaseAll,
}

#[derive(Default)]
struct MockInputSink {
    events: Mutex<Vec<RecordedEvent>>,
}

impl MockInputSink {
    fn snapshot_events(&self) -> Vec<RecordedEvent> {
        match self.events.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }
}

impl InputSink for MockInputSink {
    fn mouse_down(&self, mouse_button: MouseButton) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::MouseDown(mouse_button));
        }
        Ok(())
    }

    fn mouse_up(&self, mouse_button: MouseButton) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::MouseUp(mouse_button));
        }
        Ok(())
    }

    fn mouse_move_relative(&self, delta_x_px: i32, delta_y_px: i32) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::MouseMove(delta_x_px, delta_y_px));
        }
        Ok(())
    }

    fn mouse_move_absolute(&self, x_px: i32, y_px: i32) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::MouseMoveAbs(x_px, y_px));
        }
        Ok(())
    }

    fn mouse_scroll(&self, vertical_steps: i32) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::MouseScroll(vertical_steps));
        }
        Ok(())
    }

    fn key_down(&self, key_code: KeyCode) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::KeyDown(key_code));
        }
        Ok(())
    }

    fn key_up(&self, key_code: KeyCode) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::KeyUp(key_code));
        }
        Ok(())
    }

    fn release_all_pressed(&self) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(RecordedEvent::ReleaseAll);
        }
        Ok(())
    }
}

#[derive(Default)]
struct MockPhysicalInput {
    is_left_mouse_held: AtomicBool,
    is_space_held: AtomicBool,
    is_left_shift_held: AtomicBool,
}

impl PhysicalInputReader for MockPhysicalInput {
    fn is_mouse_pressed(&self, mouse_button: MouseButton) -> bool {
        mouse_button == MouseButton::Left && self.is_left_mouse_held.load(Ordering::SeqCst)
    }

    fn is_key_pressed(&self, key_code: KeyCode) -> bool {
        match key_code {
            KeyCode::Space => self.is_space_held.load(Ordering::SeqCst),
            KeyCode::LeftShift => self.is_left_shift_held.load(Ordering::SeqCst),
            _ => false,
        }
    }
}

#[test]
fn executes_variables_repeat_branching_type_text_and_stops_cleanly() -> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(StatementKind::SetVariable {
        variable_name: "clicks".to_string(),
        value: 0.0,
    });
    let increment_block = program.create_block(StatementKind::ChangeVariable {
        variable_name: "clicks".to_string(),
        delta_value: 1.0,
    });
    let click_block = program.create_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 1,
    });
    program.append_root_block(StatementKind::RepeatCount {
        repeat_count: 3,
        body_blocks: vec![increment_block, click_block],
    });
    let then_block = program.create_block(StatementKind::TypeText {
        text: "Hi".to_string(),
        keystroke_delay_ms: 0,
        jitter_ms: 0,
    });
    let else_block = program.create_block(StatementKind::KeyTap {
        key_code: KeyCode::Escape,
        hold_duration_ms: 1,
    });
    program.append_root_block(StatementKind::IfThenElse {
        condition: ConditionExpr::CompareVariable {
            variable_name: "clicks".to_string(),
            operator: ComparisonOperator::Equal,
            target_value: 3.0,
        },
        then_blocks: vec![then_block],
        else_blocks: vec![else_block],
    });
    program.append_root_block(StatementKind::StopScript);

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    let abort_flag = AtomicBool::new(false);
    let executed_action_count = Arc::new(AtomicU64::new(0));
    let hook_action_counter = Arc::clone(&executed_action_count);
    let mut hooks = BlockExecutionHooks {
        on_active_block_changed: None,
        on_delay_sampled_ms: None,
        on_action_executed: Some(Box::new(move || {
            hook_action_counter.fetch_add(1, Ordering::SeqCst);
        })),
    };

    let stop_reason = execute_visual_program(
        &program,
        Arc::clone(&mock_sink) as Arc<dyn InputSink>,
        mock_physical,
        &abort_flag,
        &mut hooks,
    )?;
    assert_eq!(stop_reason, ProgramStopReason::StoppedByBlock);

    let events = mock_sink.snapshot_events();
    let left_click_downs = events
        .iter()
        .filter(|event| **event == RecordedEvent::MouseDown(MouseButton::Left))
        .count();
    assert_eq!(left_click_downs, 3);
    assert!(events.contains(&RecordedEvent::KeyDown(KeyCode::LeftShift)));
    assert!(events.contains(&RecordedEvent::KeyDown(KeyCode::H)));
    assert!(events.contains(&RecordedEvent::KeyDown(KeyCode::I)));
    assert!(!events.contains(&RecordedEvent::KeyDown(KeyCode::Escape)));
    assert_eq!(events.last(), Some(&RecordedEvent::ReleaseAll));
    assert_eq!(executed_action_count.load(Ordering::SeqCst), 5);
    Ok(())
}

#[test]
fn while_input_held_aborts_immediately_and_releases_inputs() -> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::WaitRandomGaussian {
        base_delay_ms: 5,
        min_offset_ms: 1.0,
        max_offset_ms: 3.0,
        mean_offset_ms: 2.0,
        std_dev_ms: 0.5,
    });
    program.append_root_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 1,
    });

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    mock_physical
        .is_left_mouse_held
        .store(true, Ordering::SeqCst);

    let abort_flag = Arc::new(AtomicBool::new(false));
    let worker_abort = Arc::clone(&abort_flag);
    let worker_sink = Arc::clone(&mock_sink);
    let worker_physical = Arc::clone(&mock_physical);

    let handle = std::thread::spawn(move || {
        let mut hooks = BlockExecutionHooks::default();
        execute_visual_program(
            &program,
            worker_sink,
            worker_physical,
            &worker_abort,
            &mut hooks,
        )
    });

    std::thread::sleep(Duration::from_millis(35));
    abort_flag.store(true, Ordering::SeqCst);

    let stop_reason = match handle.join() {
        Ok(result) => result?,
        Err(_) => return Err("interpreter test thread panicked".to_string()),
    };
    assert_eq!(stop_reason, ProgramStopReason::Aborted);

    let events = mock_sink.snapshot_events();
    assert!(events.contains(&RecordedEvent::MouseDown(MouseButton::Left)));
    assert_eq!(events.last(), Some(&RecordedEvent::ReleaseAll));
    Ok(())
}

#[test]
fn on_input_pressed_fires_once_per_rising_edge_and_break_loop_exits_repeat() -> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::OnInputPressed {
        trigger_input: InputTrigger::Key(KeyCode::Space),
        additional_held_inputs: Vec::new(),
    });
    let click_block = program.create_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Right,
        hold_duration_ms: 1,
    });
    let break_block = program.create_block(StatementKind::BreakLoop);
    program.append_root_block(StatementKind::RepeatCount {
        repeat_count: 5,
        body_blocks: vec![click_block, break_block],
    });
    program.append_root_block(StatementKind::StopScript);

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    // Already held at startup: must NOT fire until released and pressed again (rising edge).
    mock_physical.is_space_held.store(true, Ordering::SeqCst);
    let driver_physical = Arc::clone(&mock_physical);
    let abort_flag = AtomicBool::new(false);
    let mut hooks = BlockExecutionHooks::default();

    let driver_thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        driver_physical.is_space_held.store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(15));
        driver_physical.is_space_held.store(true, Ordering::SeqCst);
    });

    let stop_reason = execute_visual_program(
        &program,
        Arc::clone(&mock_sink) as Arc<dyn InputSink>,
        mock_physical,
        &abort_flag,
        &mut hooks,
    )?;
    let _ = driver_thread.join();
    assert_eq!(stop_reason, ProgramStopReason::StoppedByBlock);

    let events = mock_sink.snapshot_events();
    let right_downs = events
        .iter()
        .filter(|event| **event == RecordedEvent::MouseDown(MouseButton::Right))
        .count();
    assert_eq!(right_downs, 1);
    Ok(())
}

#[test]
fn variable_map_enforces_maximum_variable_cap() {
    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    for variable_index in 0..=MAX_SCRIPT_VARIABLES {
        program.append_root_block(StatementKind::SetVariable {
            variable_name: format!("counter_{variable_index}"),
            value: variable_index as f64,
        });
    }
    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    let abort_flag = AtomicBool::new(false);
    let mut hooks = BlockExecutionHooks::default();

    let result =
        execute_visual_program(&program, mock_sink, mock_physical, &abort_flag, &mut hooks);
    assert!(result.is_err());
}

#[test]
fn while_input_held_chord_fires_only_when_primary_and_additional_inputs_are_pressed()
-> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: vec![InputTrigger::Key(KeyCode::LeftShift)],
    });
    program.append_root_block(StatementKind::WaitFixed { delay_ms: 4 });
    program.append_root_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 1,
    });

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    let abort_flag = Arc::new(AtomicBool::new(false));
    let worker_abort = Arc::clone(&abort_flag);
    let worker_sink = Arc::clone(&mock_sink);
    let worker_physical = Arc::clone(&mock_physical);

    let handle = std::thread::spawn(move || {
        let mut hooks = BlockExecutionHooks::default();
        execute_visual_program(
            &program,
            worker_sink,
            worker_physical,
            &worker_abort,
            &mut hooks,
        )
    });

    // Primary only: must not fire.
    mock_physical
        .is_left_mouse_held
        .store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(25));
    assert!(
        !mock_sink
            .snapshot_events()
            .contains(&RecordedEvent::MouseDown(MouseButton::Left))
    );

    // Additional only: must not fire.
    mock_physical
        .is_left_mouse_held
        .store(false, Ordering::SeqCst);
    mock_physical
        .is_left_shift_held
        .store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(25));
    assert!(
        !mock_sink
            .snapshot_events()
            .contains(&RecordedEvent::MouseDown(MouseButton::Left))
    );

    // Both held simultaneously: clicks must fire.
    mock_physical
        .is_left_mouse_held
        .store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(45));
    abort_flag.store(true, Ordering::SeqCst);

    let stop_reason = match handle.join() {
        Ok(result) => result?,
        Err(_) => return Err("chord interpreter test thread panicked".to_string()),
    };
    assert_eq!(stop_reason, ProgramStopReason::Aborted);
    assert!(
        mock_sink
            .snapshot_events()
            .contains(&RecordedEvent::MouseDown(MouseButton::Left))
    );
    Ok(())
}

#[test]
fn if_then_else_with_do_nothing_branch_executes_without_emitting_actions() -> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(StatementKind::SetVariable {
        variable_name: "skip_click".to_string(),
        value: 1.0,
    });
    let noop_block = program.create_block(StatementKind::DoNothing);
    let noop_block_id = noop_block.id;
    let fallback_click = program.create_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 1,
    });
    program.append_root_block(StatementKind::IfThenElse {
        condition: ConditionExpr::CompareVariable {
            variable_name: "skip_click".to_string(),
            operator: ComparisonOperator::Equal,
            target_value: 1.0,
        },
        then_blocks: vec![noop_block],
        else_blocks: vec![fallback_click],
    });
    program.append_root_block(StatementKind::StopScript);

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    let abort_flag = AtomicBool::new(false);
    let visited_block_ids = Arc::new(Mutex::new(Vec::<BlockId>::new()));
    let hook_visited = Arc::clone(&visited_block_ids);
    let action_count = Arc::new(AtomicU64::new(0));
    let hook_actions = Arc::clone(&action_count);

    let mut hooks = BlockExecutionHooks {
        on_active_block_changed: Some(Box::new(move |maybe_block_id| {
            if let Some(block_id) = maybe_block_id
                && let Ok(mut guard) = hook_visited.lock()
            {
                guard.push(block_id);
            }
        })),
        on_delay_sampled_ms: None,
        on_action_executed: Some(Box::new(move || {
            hook_actions.fetch_add(1, Ordering::SeqCst);
        })),
    };

    let stop_reason = execute_visual_program(
        &program,
        Arc::clone(&mock_sink) as Arc<dyn InputSink>,
        mock_physical,
        &abort_flag,
        &mut hooks,
    )?;

    assert_eq!(stop_reason, ProgramStopReason::StoppedByBlock);
    assert_eq!(action_count.load(Ordering::SeqCst), 0);
    assert_eq!(mock_sink.snapshot_events(), vec![RecordedEvent::ReleaseAll]);
    let visited = visited_block_ids
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    assert!(visited.contains(&noop_block_id));
    Ok(())
}

#[test]
fn mouse_hold_while_pressed_holds_across_ticks_and_releases_on_physical_release()
-> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(StatementKind::MouseHoldWhilePressed {
        button: MouseButton::Left,
        watch_input: InputTrigger::Mouse(MouseButton::Left),
    });
    program.append_root_block(StatementKind::StopScript);

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    mock_physical
        .is_left_mouse_held
        .store(true, Ordering::SeqCst);

    let abort_flag = Arc::new(AtomicBool::new(false));
    let worker_sink = Arc::clone(&mock_sink);
    let worker_physical = Arc::clone(&mock_physical);
    let worker_abort = Arc::clone(&abort_flag);

    let worker_handle = std::thread::spawn(move || {
        let mut hooks = BlockExecutionHooks::default();
        execute_visual_program(
            &program,
            worker_sink,
            worker_physical,
            &worker_abort,
            &mut hooks,
        )
    });

    std::thread::sleep(Duration::from_millis(30));
    let mid_hold_events = mock_sink.snapshot_events();
    assert_eq!(
        mid_hold_events,
        vec![RecordedEvent::MouseDown(MouseButton::Left)]
    );

    mock_physical
        .is_left_mouse_held
        .store(false, Ordering::SeqCst);

    let stop_reason = match worker_handle.join() {
        Ok(result) => result?,
        Err(_) => return Err("mouse hold test thread panicked".to_string()),
    };
    assert_eq!(stop_reason, ProgramStopReason::StoppedByBlock);
    assert_eq!(
        mock_sink.snapshot_events(),
        vec![
            RecordedEvent::MouseDown(MouseButton::Left),
            RecordedEvent::MouseUp(MouseButton::Left),
            RecordedEvent::ReleaseAll,
        ]
    );
    Ok(())
}

#[test]
fn mouse_hold_while_pressed_skips_when_unpressed_and_releases_on_emergency_abort()
-> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(StatementKind::MouseHoldWhilePressed {
        button: MouseButton::Left,
        watch_input: InputTrigger::Mouse(MouseButton::Left),
    });
    program.append_root_block(StatementKind::StopScript);

    let skipped_sink = Arc::new(MockInputSink::default());
    let unpressed_physical = Arc::new(MockPhysicalInput::default());
    let abort_flag = AtomicBool::new(false);
    let mut hooks = BlockExecutionHooks::default();
    let skip_reason = execute_visual_program(
        &program,
        Arc::clone(&skipped_sink) as Arc<dyn InputSink>,
        unpressed_physical,
        &abort_flag,
        &mut hooks,
    )?;
    assert_eq!(skip_reason, ProgramStopReason::StoppedByBlock);
    assert_eq!(
        skipped_sink.snapshot_events(),
        vec![RecordedEvent::ReleaseAll]
    );

    let abort_sink = Arc::new(MockInputSink::default());
    let held_physical = Arc::new(MockPhysicalInput::default());
    held_physical
        .is_left_mouse_held
        .store(true, Ordering::SeqCst);
    let emergency_abort = Arc::new(AtomicBool::new(false));
    let worker_sink = Arc::clone(&abort_sink);
    let worker_physical = Arc::clone(&held_physical);
    let worker_abort = Arc::clone(&emergency_abort);

    let worker_handle = std::thread::spawn(move || {
        let mut worker_hooks = BlockExecutionHooks::default();
        execute_visual_program(
            &program,
            worker_sink,
            worker_physical,
            &worker_abort,
            &mut worker_hooks,
        )
    });

    std::thread::sleep(Duration::from_millis(20));
    emergency_abort.store(true, Ordering::SeqCst);

    let stop_reason = match worker_handle.join() {
        Ok(result) => result?,
        Err(_) => return Err("mouse hold abort test thread panicked".to_string()),
    };
    assert_eq!(stop_reason, ProgramStopReason::Aborted);
    assert_eq!(
        abort_sink.snapshot_events(),
        vec![
            RecordedEvent::MouseDown(MouseButton::Left),
            RecordedEvent::MouseUp(MouseButton::Left),
            RecordedEvent::ReleaseAll,
        ]
    );
    Ok(())
}

#[test]
fn run_custom_block_executes_nested_tiles_and_guards_cycles_and_depth() -> Result<(), String> {
    let mut inner_tile = CustomBlockDefinition::from_statements(
        "Inner Increment",
        "Increments combo and taps E",
        CustomBlockColor::Teal,
        vec![
            StatementBlock {
                id: BlockId(1),
                kind: StatementKind::ChangeVariable {
                    variable_name: "combo".to_string(),
                    delta_value: 2.0,
                },
            },
            StatementBlock {
                id: BlockId(2),
                kind: StatementKind::KeyTap {
                    key_code: KeyCode::E,
                    hold_duration_ms: 1,
                },
            },
        ],
    );
    inner_tile.id = "tile-inner".to_string();

    let mut outer_tile = CustomBlockDefinition::from_statements(
        "Outer Combo",
        "Calls inner tile",
        CustomBlockColor::Coral,
        vec![
            StatementBlock {
                id: BlockId(1),
                kind: StatementKind::RunCustomBlock {
                    custom_block_id: "tile-inner".to_string(),
                    cached_name: "Inner Increment".to_string(),
                },
            },
            StatementBlock {
                id: BlockId(2),
                kind: StatementKind::MouseClick {
                    mouse_button: MouseButton::Left,
                    hold_duration_ms: 1,
                },
            },
        ],
    );
    outer_tile.id = "tile-outer".to_string();

    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(StatementKind::SetVariable {
        variable_name: "combo".to_string(),
        value: 1.0,
    });
    let custom_call_id = program.append_root_block(StatementKind::RunCustomBlock {
        custom_block_id: "tile-outer".to_string(),
        cached_name: "Outer Combo".to_string(),
    });
    let confirm_block = program.create_block(StatementKind::KeyTap {
        key_code: KeyCode::Space,
        hold_duration_ms: 1,
    });
    program.append_root_block(StatementKind::IfThen {
        condition: ConditionExpr::CompareVariable {
            variable_name: "combo".to_string(),
            operator: ComparisonOperator::Equal,
            target_value: 3.0,
        },
        then_blocks: vec![confirm_block],
    });
    program.append_root_block(StatementKind::StopScript);

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    let abort_flag = AtomicBool::new(false);
    let visited_ids = Arc::new(Mutex::new(Vec::<BlockId>::new()));
    let hook_visited = Arc::clone(&visited_ids);
    let mut hooks = BlockExecutionHooks {
        on_active_block_changed: Some(Box::new(move |maybe_block_id| {
            if let Some(block_id) = maybe_block_id
                && let Ok(mut guard) = hook_visited.lock()
            {
                guard.push(block_id);
            }
        })),
        on_delay_sampled_ms: None,
        on_action_executed: None,
    };

    let library = vec![outer_tile, inner_tile];
    let stop_reason = execute_visual_program_with_request(
        VisualExecutionRequest {
            program: &program,
            custom_blocks: &library,
            recordings: &[],
            input_sink: Arc::clone(&mock_sink) as Arc<dyn InputSink>,
            physical_input: mock_physical,
            abort_flag: &abort_flag,
        },
        &mut hooks,
    )?;
    assert_eq!(stop_reason, ProgramStopReason::StoppedByBlock);
    let events = mock_sink.snapshot_events();
    assert!(events.contains(&RecordedEvent::KeyDown(KeyCode::E)));
    assert!(events.contains(&RecordedEvent::MouseDown(MouseButton::Left)));
    assert!(events.contains(&RecordedEvent::KeyDown(KeyCode::Space)));
    assert_eq!(events.last(), Some(&RecordedEvent::ReleaseAll));
    let visited = visited_ids
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    assert!(visited.contains(&custom_call_id));

    let mut cyclic_tile = CustomBlockDefinition::from_statements(
        "Cyclic Tile",
        "",
        CustomBlockColor::Gold,
        vec![StatementBlock {
            id: BlockId(1),
            kind: StatementKind::RunCustomBlock {
                custom_block_id: "tile-cycle".to_string(),
                cached_name: "Cyclic Tile".to_string(),
            },
        }],
    );
    cyclic_tile.id = "tile-cycle".to_string();

    let mut cycle_program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    cycle_program.append_root_block(StatementKind::RunCustomBlock {
        custom_block_id: "tile-cycle".to_string(),
        cached_name: "Cyclic Tile".to_string(),
    });
    let cycle_sink = Arc::new(MockInputSink::default());
    let cycle_outcome = execute_visual_program_with_request(
        VisualExecutionRequest {
            program: &cycle_program,
            custom_blocks: &[cyclic_tile],
            recordings: &[],
            input_sink: Arc::clone(&cycle_sink) as Arc<dyn InputSink>,
            physical_input: Arc::new(MockPhysicalInput::default()),
            abort_flag: &abort_flag,
        },
        &mut BlockExecutionHooks::default(),
    );
    assert!(cycle_outcome.is_err());
    assert_eq!(
        cycle_sink.snapshot_events(),
        vec![RecordedEvent::ReleaseAll]
    );
    Ok(())
}

#[test]
fn on_input_toggle_ignores_preheld_startup_and_latches_toggle_off_mid_wait() -> Result<(), String> {
    let mut program = VisualProgram::new(TriggerBlock::OnInputToggle {
        trigger_input: InputTrigger::Key(KeyCode::Space),
        additional_held_inputs: Vec::new(),
    });
    program.append_root_block(StatementKind::WaitFixed { delay_ms: 2_000 });
    program.append_root_block(StatementKind::MouseClick {
        mouse_button: MouseButton::Left,
        hold_duration_ms: 1,
    });

    let mock_sink = Arc::new(MockInputSink::default());
    let mock_physical = Arc::new(MockPhysicalInput::default());
    // Space starts already held: must NOT spuriously toggle ON at startup.
    mock_physical.is_space_held.store(true, Ordering::SeqCst);
    let abort_flag = Arc::new(AtomicBool::new(false));
    let worker_sink = Arc::clone(&mock_sink);
    let worker_physical = Arc::clone(&mock_physical);
    let worker_abort = Arc::clone(&abort_flag);

    let worker_handle = std::thread::spawn(move || {
        let mut hooks = BlockExecutionHooks::default();
        execute_visual_program(
            &program,
            worker_sink,
            worker_physical,
            &worker_abort,
            &mut hooks,
        )
    });

    std::thread::sleep(Duration::from_millis(25));
    assert!(mock_sink.snapshot_events().is_empty());

    // Release and press Space to toggle ON, entering the 2000 ms WaitFixed.
    mock_physical.is_space_held.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(15));
    mock_physical.is_space_held.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));

    // Release and tap Space again mid-wait to toggle OFF cleanly.
    mock_physical.is_space_held.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(15));
    mock_physical.is_space_held.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(25));
    mock_physical.is_space_held.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));

    abort_flag.store(true, Ordering::SeqCst);
    let stop_reason = match worker_handle.join() {
        Ok(result) => result?,
        Err(_) => return Err("toggle test thread panicked".to_string()),
    };
    assert_eq!(stop_reason, ProgramStopReason::Aborted);
    let events = mock_sink.snapshot_events();
    assert!(
        !events.contains(&RecordedEvent::MouseDown(MouseButton::Left)),
        "toggle-OFF tap mid-wait must cancel the body before MouseClick runs"
    );
    Ok(())
}
