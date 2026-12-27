use super::*;

#[test]
fn visual_program_supports_nested_insert_move_remove_and_emitted_keys() {
    let mut program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: Vec::new(),
    });
    let loop_id = program.append_root_block(StatementKind::RepeatCount {
        repeat_count: 3,
        body_blocks: Vec::new(),
    });
    let tap_block = program.create_block(StatementKind::KeyTap {
        key_code: KeyCode::E,
        hold_duration_ms: 15,
    });
    let tap_id = tap_block.id;
    assert!(program.insert_block(
        BlockSlotTarget::LoopBody {
            parent_block_id: loop_id,
            insert_index: 0,
        },
        tap_block,
    ));

    let type_id = program.append_root_block(StatementKind::TypeText {
        text: "Go!".to_string(),
        keystroke_delay_ms: 15,
        jitter_ms: 5,
    });

    assert!(!program.move_block(
        loop_id,
        BlockSlotTarget::LoopBody {
            parent_block_id: loop_id,
            insert_index: 0,
        }
    ));

    assert!(program.move_block(
        type_id,
        BlockSlotTarget::LoopBody {
            parent_block_id: loop_id,
            insert_index: 1,
        }
    ));
    assert_eq!(program.total_block_count(), 3);
    assert_eq!(program.max_nesting_depth(), 1);

    let emitted = program.collect_emitted_keys();
    assert!(emitted.contains(&KeyCode::E));
    assert!(emitted.contains(&KeyCode::G));
    assert!(emitted.contains(&KeyCode::O));
    assert!(emitted.contains(&KeyCode::Digit1));
    assert!(emitted.contains(&KeyCode::LeftShift));

    assert!(program.remove_block(tap_id).is_some());
    assert!(!program.contains_block_id(tap_id));
}

#[test]
fn trigger_block_deserializes_legacy_json_and_round_trips_chords_and_do_nothing()
-> Result<(), serde_json::Error> {
    let legacy_json =
        r#"{"kind":"while_input_held","trigger_input":{"kind":"mouse","code":"left"}}"#;
    let legacy_trigger: TriggerBlock = serde_json::from_str(legacy_json)?;
    assert_eq!(
        legacy_trigger,
        TriggerBlock::WhileInputHeld {
            trigger_input: InputTrigger::Mouse(MouseButton::Left),
            additional_held_inputs: Vec::new(),
        }
    );
    assert_eq!(legacy_trigger.display_label(), "While Left Mouse is held");

    let mut chord_program = VisualProgram::new(TriggerBlock::WhileInputHeld {
        trigger_input: InputTrigger::Mouse(MouseButton::Left),
        additional_held_inputs: vec![InputTrigger::Key(KeyCode::LeftShift)],
    });
    chord_program.append_root_block(StatementKind::DoNothing);
    assert_eq!(
        chord_program.trigger.display_label(),
        "While Left Mouse + Left Shift are held"
    );
    assert_eq!(
        chord_program.trigger.all_trigger_inputs(),
        vec![
            InputTrigger::Mouse(MouseButton::Left),
            InputTrigger::Key(KeyCode::LeftShift),
        ]
    );
    assert_eq!(StatementKind::DoNothing.category(), BlockCategory::Control);
    assert_eq!(StatementKind::DoNothing.title(), "Do Nothing");

    let serialized_program = serde_json::to_string(&chord_program)?;
    let deserialized_program: VisualProgram = serde_json::from_str(&serialized_program)?;
    assert_eq!(deserialized_program, chord_program);
    Ok(())
}
