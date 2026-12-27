use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use clickforge_sdk::{InputTrigger, KeyCode, MouseButton, RecordedInputAction, RecordedInputEvent};

use crate::engine::block_interpreter::{
    BlockExecutionHooks, ProgramStopReason, VisualExecutionRequest,
    execute_visual_program_with_request,
};
use crate::models::{
    InputError, InputSink, PhysicalInputReader, RecordedClip, StatementKind, TriggerBlock,
    VisualProgram,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ev {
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
struct SinkSpy {
    events: Mutex<Vec<Ev>>,
}

impl SinkSpy {
    fn snapshot(&self) -> Vec<Ev> {
        self.events
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
    }
}

impl InputSink for SinkSpy {
    fn mouse_down(&self, button: MouseButton) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::MouseDown(button));
        }
        Ok(())
    }
    fn mouse_up(&self, button: MouseButton) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::MouseUp(button));
        }
        Ok(())
    }
    fn mouse_move_relative(&self, dx: i32, dy: i32) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::MouseMove(dx, dy));
        }
        Ok(())
    }
    fn mouse_move_absolute(&self, x: i32, y: i32) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::MouseMoveAbs(x, y));
        }
        Ok(())
    }
    fn mouse_scroll(&self, steps: i32) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::MouseScroll(steps));
        }
        Ok(())
    }
    fn key_down(&self, key: KeyCode) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::KeyDown(key));
        }
        Ok(())
    }
    fn key_up(&self, key: KeyCode) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::KeyUp(key));
        }
        Ok(())
    }
    fn release_all_pressed(&self) -> Result<(), InputError> {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(Ev::ReleaseAll);
        }
        Ok(())
    }
}

struct IdlePhysical;

impl PhysicalInputReader for IdlePhysical {
    fn is_mouse_pressed(&self, _button: MouseButton) -> bool {
        false
    }
    fn is_key_pressed(&self, _key: KeyCode) -> bool {
        false
    }
}

#[test]
fn executes_position_hold_click_and_recording_with_guaranteed_release() -> Result<(), String> {
    let clip = RecordedClip {
        id: "rec-combo".to_string(),
        name: "Combo".to_string(),
        description: String::new(),
        events: vec![
            RecordedInputEvent {
                at_us: 0,
                action: RecordedInputAction::KeyDown {
                    key_code: KeyCode::E,
                },
            },
            RecordedInputEvent {
                at_us: 8_000,
                action: RecordedInputAction::MouseDown {
                    mouse_button: MouseButton::Left,
                },
            },
            RecordedInputEvent {
                at_us: 16_000,
                action: RecordedInputAction::MouseMoveRelative {
                    delta_x_px: 10,
                    delta_y_px: -5,
                },
            },
        ],
        updated_at_epoch_ms: 0,
    };

    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(StatementKind::MouseMoveTo { x_px: 10, y_px: 20 });
    program.append_root_block(StatementKind::MouseClickAt {
        mouse_button: MouseButton::Right,
        x_px: 120,
        y_px: 240,
        hold_duration_ms: 2,
    });
    program.append_root_block(StatementKind::HoldInputAndClickAt {
        hold_input: InputTrigger::Key(KeyCode::LeftShift),
        mouse_button: MouseButton::Left,
        x_px: 320,
        y_px: 480,
        hold_duration_ms: 2,
    });
    program.append_root_block(StatementKind::PlayRecording {
        recording_id: clip.id.clone(),
        cached_name: clip.name.clone(),
        speed_multiplier: 4.0,
        event_count: clip.events.len() as u32,
        duration_ms: clip.duration_ms(),
    });
    program.append_root_block(StatementKind::StopScript);

    let sink = Arc::new(SinkSpy::default());
    let abort_flag = AtomicBool::new(false);
    let reason = execute_visual_program_with_request(
        VisualExecutionRequest {
            program: &program,
            custom_blocks: &[],
            recordings: &[clip],
            input_sink: Arc::clone(&sink) as Arc<dyn InputSink>,
            physical_input: Arc::new(IdlePhysical),
            abort_flag: &abort_flag,
        },
        &mut BlockExecutionHooks::default(),
    )?;
    assert_eq!(reason, ProgramStopReason::StoppedByBlock);
    let ev = sink.snapshot();
    let shift_dn = ev
        .iter()
        .position(|e| *e == Ev::KeyDown(KeyCode::LeftShift));
    let abs_pos = ev.iter().position(|e| *e == Ev::MouseMoveAbs(320, 480));
    let shift_up = ev.iter().position(|e| *e == Ev::KeyUp(KeyCode::LeftShift));
    assert!(shift_dn < abs_pos && abs_pos < shift_up);
    assert!(ev.contains(&Ev::MouseMoveAbs(10, 20)));
    assert!(ev.contains(&Ev::MouseMoveAbs(120, 240)));
    assert!(ev.contains(&Ev::MouseUp(MouseButton::Left)));
    assert!(ev.contains(&Ev::KeyUp(KeyCode::E)));
    assert_eq!(ev.last(), Some(&Ev::ReleaseAll));
    Ok(())
}

#[test]
fn aborting_recording_mid_wait_releases_all_held_inputs() -> Result<(), String> {
    let clip = RecordedClip {
        id: "rec-abort".to_string(),
        name: "Abortable".to_string(),
        description: String::new(),
        events: vec![
            RecordedInputEvent {
                at_us: 0,
                action: RecordedInputAction::KeyDown {
                    key_code: KeyCode::LeftCtrl,
                },
            },
            RecordedInputEvent {
                at_us: 1_000,
                action: RecordedInputAction::MouseDown {
                    mouse_button: MouseButton::Right,
                },
            },
            RecordedInputEvent {
                at_us: 2_000_000,
                action: RecordedInputAction::KeyUp {
                    key_code: KeyCode::LeftCtrl,
                },
            },
        ],
        updated_at_epoch_ms: 0,
    };

    let mut program = VisualProgram::new(TriggerBlock::LoopWhileActive);
    program.append_root_block(clip.to_statement_kind());

    let sink = Arc::new(SinkSpy::default());
    let abort_flag = Arc::new(AtomicBool::new(false));
    let tripper = Arc::clone(&abort_flag);
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        tripper.store(true, Ordering::SeqCst);
    });

    let reason = execute_visual_program_with_request(
        VisualExecutionRequest {
            program: &program,
            custom_blocks: &[],
            recordings: &[clip],
            input_sink: Arc::clone(&sink) as Arc<dyn InputSink>,
            physical_input: Arc::new(IdlePhysical),
            abort_flag: &abort_flag,
        },
        &mut BlockExecutionHooks::default(),
    )?;
    let _ = handle.join();
    assert_eq!(reason, ProgramStopReason::Aborted);
    let ev = sink.snapshot();
    assert!(ev.contains(&Ev::MouseUp(MouseButton::Right)));
    assert!(ev.contains(&Ev::KeyUp(KeyCode::LeftCtrl)));
    assert_eq!(ev.last(), Some(&Ev::ReleaseAll));
    Ok(())
}
